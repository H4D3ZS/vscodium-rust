# Workbench Preview for Apple Silicon

The standalone native preview includes a GPUI file editor, a manually operated
Bash PTY, local chat, and Source Review for the open document. It uses the
workspace's terminal emulator and language detection.

## Build a disk image

```sh
git submodule update --init --depth 1 -- third_party/craft-anything
cargo xtask preview-dmg
```

The Rust packager creates the disk image and SHA-256 checksum in `dist/`. The
preview app is ad hoc signed for local testing.

## Test the preview

Open a file or create one by typing in the editor and choosing **Save**. Choose
**Start shell** to open the manual terminal and use the command field to send
input to Bash. The shell starts in the open file's directory or your home
directory.

Start an OpenAI-compatible model server on the same Mac. Enter its numeric
loopback URL in **Local AI** and optionally choose a model ID. Leaving the ID
blank uses the first loaded model. **Source Review** sends a bounded excerpt
from the open editor buffer and asks for file and line citations and fixes.
