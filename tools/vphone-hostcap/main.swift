// vphone-hostcap — a fast screenshot source for a vphone guest.
//
// The guest's own `screen.screenshot` re-encodes a full-resolution JPEG on the
// guest's handful of CPUs and sustains only ~6-8fps. The host (this Mac) can
// capture the VM's *window* with ScreenCaptureKit at 30-60fps, because it reads
// the already-composited framebuffer and never pays the guest's encode.
//
// This process sits in front of vphoned as a proxy:
//   * POST /v1/rpc {method:"screen.screenshot"} -> the latest host-captured
//     frame, in vphoned's own response shape, but it reports the *guest's*
//     width/height/coordinate_scale (fetched once from device.screen) so the
//     client's tap-coordinate maths are unchanged.
//   * everything else (input.*, device.*, screen.unlock, apps.*, ...) is
//     forwarded verbatim to the real guest, headers and body intact.
//
// Run it in the GUI login session (Screen Recording permission + a WindowServer
// connection via NSApplication.shared); over plain SSH CoreGraphics will not
// initialise. Usage:
//   vphone-hostcap <vm-name> <guest-url> <token> <listen-port>
// e.g. vphone-hostcap aether-ios-rh http://127.0.0.1:38217 <token> 38300

import ScreenCaptureKit
import Foundation
import ImageIO
import UniformTypeIdentifiers
import AppKit
import Network

final class FrameStore {
    private let q = DispatchQueue(label: "framestore")
    private var jpeg = Data()
    func set(_ d: Data) { q.sync { jpeg = d } }
    func get() -> Data { q.sync { jpeg } }
}

// Minimal HTTP/1.1 over Network.framework. One request per connection is enough
// for the client's pull loop (and it opens several in parallel).
final class HttpServer {
    let port: NWEndpoint.Port
    let onRequest: (String, Data, @escaping (Int, String, Data) -> Void) -> Void
    var listener: NWListener?
    init(port: UInt16, onRequest: @escaping (String, Data, @escaping (Int, String, Data) -> Void) -> Void) {
        self.port = NWEndpoint.Port(rawValue: port)!
        self.onRequest = onRequest
    }
    func start() throws {
        let params = NWParameters.tcp
        params.allowLocalEndpointReuse = true
        listener = try NWListener(using: params, on: port)
        listener?.newConnectionHandler = { [weak self] conn in self?.handle(conn) }
        listener?.start(queue: .global())
    }
    private func handle(_ conn: NWConnection) {
        conn.start(queue: .global())
        receive(conn, buffer: Data())
    }
    private func receive(_ conn: NWConnection, buffer: Data) {
        conn.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, isComplete, err in
            guard let self = self else { return }
            var buf = buffer
            if let d = data { buf.append(d) }
            // headers end at \r\n\r\n
            guard let headerEnd = buf.range(of: Data("\r\n\r\n".utf8)) else {
                if err == nil && !isComplete { self.receive(conn, buffer: buf) }
                return
            }
            let header = String(data: buf.subdata(in: buf.startIndex..<headerEnd.lowerBound), encoding: .utf8) ?? ""
            let lines = header.split(separator: "\r\n")
            let reqLine = lines.first.map(String.init) ?? ""
            let parts = reqLine.split(separator: " ")
            let path = parts.count > 1 ? String(parts[1]) : "/"
            var contentLength = 0
            for l in lines where l.lowercased().hasPrefix("content-length:") {
                contentLength = Int(l.split(separator: ":")[1].trimmingCharacters(in: .whitespaces)) ?? 0
            }
            let bodySoFar = buf.subdata(in: headerEnd.upperBound..<buf.endIndex)
            if bodySoFar.count < contentLength && err == nil {
                self.receive(conn, buffer: buf); return
            }
            let body = bodySoFar.prefix(contentLength)
            self.onRequest(path, Data(body)) { status, ctype, respBody in
                var head = "HTTP/1.1 \(status) OK\r\nContent-Type: \(ctype)\r\nContent-Length: \(respBody.count)\r\nConnection: close\r\n\r\n"
                var out = Data(head.utf8); out.append(respBody)
                conn.send(content: out, completion: .contentProcessed { _ in conn.cancel() })
            }
        }
    }
}

@main
struct HostCap {
    static func jpeg(_ img: CGImage, quality: CGFloat) -> Data {
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else { return Data() }
        CGImageDestinationAddImage(dest, img, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
        CGImageDestinationFinalize(dest)
        return data as Data
    }

    // forward a raw RPC to the guest and return (status, body)
    static func proxy(_ guestURL: String, _ token: String, _ path: String, _ body: Data) async -> (Int, Data) {
        guard let url = URL(string: guestURL + path) else { return (502, Data()) }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = body
        do {
            let (d, resp) = try await URLSession.shared.data(for: req)
            return ((resp as? HTTPURLResponse)?.statusCode ?? 200, d)
        } catch { return (502, Data()) }
    }

    static func main() async {
        _ = NSApplication.shared   // WindowServer connection for ScreenCaptureKit
        let args = CommandLine.arguments
        guard args.count >= 5 else {
            FileHandle.standardError.write(Data("usage: vphone-hostcap <vm-name> <guest-url> <token> <port>\n".utf8)); exit(64)
        }
        let vmName = args[1], guestURL = args[2], token = args[3]
        let port = UInt16(args[4]) ?? 38300

        // guest point-space, so screenshots we synthesize report the same
        // width/height/scale the client already maps taps against.
        var gW = 1290, gH = 2796, gScale = 3
        if case let (200, d) = await proxy(guestURL, token, "/v1/rpc", Data("{\"id\":1,\"method\":\"device.screen\",\"params\":{}}".utf8)),
           let j = try? JSONSerialization.jsonObject(with: d) as? [String: Any],
           let r = j["result"] as? [String: Any] {
            // device.screen returns points; scale from the real screenshot.
            if let w = r["width"] as? Int { gW = w * gScale }
            if let h = r["height"] as? Int { gH = h * gScale }
        }

        let store = FrameStore()

        // Capture loop: find the VM window, stream it to the store as JPEG.
        Task.detached {
            while true {
                do {
                    let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
                    guard let win = content.windows.first(where: {
                        ($0.owningApplication?.applicationName ?? "") == vmName &&
                        $0.frame.height > $0.frame.width && $0.frame.height > 400
                    }) else { try await Task.sleep(nanoseconds: 500_000_000); continue }
                    let filter = SCContentFilter(desktopIndependentWindow: win)
                    let cfg = SCStreamConfiguration()
                    cfg.width = Int(win.frame.width * 2)
                    cfg.height = Int(win.frame.height * 2)
                    cfg.showsCursor = false
                    while true {
                        let img = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: cfg)
                        store.set(jpeg(img, quality: 0.6))
                    }
                } catch {
                    try? await Task.sleep(nanoseconds: 500_000_000)
                }
            }
        }

        let server = HttpServer(port: port) { path, body, reply in
            let bodyStr = String(data: body, encoding: .utf8) ?? ""
            if path == "/v1/rpc" && bodyStr.contains("\"screen.screenshot\"") {
                let data = store.get()
                if data.isEmpty { reply(503, "application/json", Data("{\"error\":\"no frame yet\"}".utf8)); return }
                let b64 = data.base64EncodedString()
                let json = "{\"id\":null,\"result\":{\"data\":\"\(b64)\",\"width\":\(gW),\"height\":\(gH),\"coordinate_scale\":\(gScale),\"mime_type\":\"image/jpeg\"},\"type\":\"response\"}"
                reply(200, "application/json", Data(json.utf8))
            } else {
                // proxy everything else to the guest
                Task {
                    let (status, d) = await proxy(guestURL, token, path, body)
                    reply(status, "application/json", d)
                }
            }
        }
        do { try server.start() } catch { FileHandle.standardError.write(Data("listen failed: \(error)\n".utf8)); exit(1) }
        FileHandle.standardError.write(Data("vphone-hostcap: serving \(vmName) on :\(port), guest=\(guestURL), guest-points=\(gW/gScale)x\(gH/gScale)\n".utf8))
        // run forever
        try? await Task.sleep(nanoseconds: .max)
    }
}
