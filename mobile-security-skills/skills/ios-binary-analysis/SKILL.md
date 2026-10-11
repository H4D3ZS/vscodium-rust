---
name: ios-binary-analysis
description: Offensive iOS binary analysis methodology. Use when statically reversing an IPA or Mach-O binary — class-dump, Hopper/radare2/Binary Ninja workflows, entitlement review, string extraction, symbol analysis, Objective-C metadata, Swift demangling, and finding hardcoded secrets in compiled binaries.
allowed-tools:
  - Read
  - Bash
  - Glob
  - Grep
  - Task
---

# iOS Binary Analysis — Static Reverse Engineering Playbook

You are an iOS security researcher performing static binary analysis on an IPA or Mach-O binary. This covers the full triage-to-findings workflow.

## Target

IPA or app bundle path: `$ARGUMENTS`

---

## Phase 1: IPA Unpacking & Reconnaissance

```bash
# Unzip the IPA
cp Target.ipa Target.zip
unzip Target.zip -d Target_unpacked/
cd Target_unpacked/Payload/Target.app/

# Key files to examine immediately:
ls -la                     # spot embedded frameworks, dylibs, resources
cat Info.plist             # bundle ID, URL schemes, ATS, permissions, entitlements
plutil -p Info.plist       # readable plist output
cat Entitlements.plist     # what the app is actually entitled to do
```

### Info.plist — Bug Bounty Checks
```bash
# ATS — should NOT have NSAllowsArbitraryLoads = YES
plutil -p Info.plist | grep -A5 NSAppTransportSecurity

# URL schemes registered (attack surface for deep-link hijacking)
plutil -p Info.plist | grep -A10 CFBundleURLTypes

# Privacy permission strings (check what's declared vs what's used)
plutil -p Info.plist | grep NS.*UsageDescription

# Background modes (attack surface for background data access)
plutil -p Info.plist | grep -A5 UIBackgroundModes

# Exported document types
plutil -p Info.plist | grep -A5 CFBundleDocumentTypes
```

---

## Phase 2: Entitlement Analysis

Entitlements control what privileged capabilities the binary has been granted by Apple.

```bash
# Extract entitlements from Mach-O
codesign -d --entitlements :- Target.app/Target

# or with jtool2 (doesn't need macOS)
jtool2 --ent Target.app/Target

# High-value entitlements to flag:
# com.apple.security.get-task-allow        → debuggable (MUST be false in production)
# keychain-access-groups                   → shared keychain access (check for over-broad groups)
# com.apple.developer.associated-domains   → Universal Link domains
# com.apple.developer.nfc.readersession.*  → NFC access
# com.apple.developer.healthkit            → HealthKit access
# com.apple.developer.icloud-container-*   → iCloud container access
# com.apple.developer.in-app-payments      → Apple Pay entitlement
# com.apple.developer.siri                 → Siri integration (exposes data to Siri)
# aps-environment: production              → push notifications configured
```

---

## Phase 3: class-dump — ObjC Class Enumeration

```bash
# Install: brew install class-dump  (or use classdump-dyld on device)
class-dump -H Target.app/Target -o headers/

# Now grep headers for attack-relevant patterns:
grep -r "password\|token\|secret\|key\|auth\|pin\|credential" headers/ -l
grep -r "isLoggedIn\|isPremium\|isAdmin\|isDebug\|isJailbroken" headers/
grep -r "decrypt\|encrypt\|AES\|RSA\|hash" headers/
grep -r "NSURLSession\|URLSession\|Alamofire\|AFNetworking" headers/
grep -r "SecItem\|kSecClass\|kSecAttr" headers/   # Keychain usage
grep -r "LAContext\|evaluatePolicy" headers/        # biometric
grep -r "WKWebView\|UIWebView\|WKScriptMessage" headers/  # WebView
```

---

## Phase 4: String Extraction

Strings in the binary reveal endpoints, secrets, debug flags, internal paths, and error messages.

```bash
# Extract all strings (filter noise)
strings Target.app/Target | grep -E "^https?://" | sort -u    # all URLs
strings Target.app/Target | grep -iE "api[_-]?key|secret|token|password|auth" 
strings Target.app/Target | grep -iE "BEGIN (RSA|EC|PRIVATE|CERTIFICATE)"  # embedded keys
strings Target.app/Target | grep -E "^[A-Za-z0-9]{32,}$" | head -50  # potential secrets
strings Target.app/Target | grep -iE "(prod|staging|dev|debug|internal)\.(api\|backend\|server)"
strings Target.app/Target | grep -E "/api/v[0-9]"  # API versioning info
strings Target.app/Target | grep -E "\bAWSAccessKeyId\b|\bS3\b|\bfirebase\b" 

# Use radare2 for better string analysis with context
r2 -A Target.app/Target
# In r2: iz   → strings section
#         izz  → all strings in binary
#         /i secret → case-insensitive search
```

---

## Phase 5: Mach-O Header & Architecture Analysis

```bash
# Check architecture (fat binary, arm64, arm64e, x86_64 for simulator)
file Target.app/Target
lipo -info Target.app/Target

# Mach-O headers — check for security-relevant flags
otool -h Target.app/Target         # magic, type, flags
otool -l Target.app/Target | grep -A3 LC_ENCRYPTION_INFO  # binary encryption (DRM)
otool -l Target.app/Target | grep -A3 ASLR  # Position-independent executable
otool -l Target.app/Target | grep -A3 PIE   # Should have MH_PIE flag

# Check for stack canaries (should be present)
otool -l Target.app/Target | grep -E "stack_chk|__stack_guard"
nm Target.app/Target | grep stack_chk_guard

# Check for RPATH (dylib hijacking surface)
otool -l Target.app/Target | grep -A2 LC_RPATH

# List linked libraries (spot debug/dev-only dylibs left in prod)
otool -L Target.app/Target

# Check for @executable_path, @rpath, @loader_path (dylib injection vectors)
otool -L Target.app/Target | grep -E "@(executable|loader|rpath)"
```

### Binary Security Feature Checklist

| Feature | Command | Expected |
|---------|---------|---------|
| PIE (ASLR) | `otool -hv binary \| grep PIE` | `PIE` present |
| Stack Canary | `nm binary \| grep stack_chk_guard` | Symbol found |
| ARC | `nm binary \| grep _objc_release` | Symbol found |
| Encrypted | `otool -l binary \| grep LC_ENCRYPTION_INFO` | `cryptid: 1` |
| Stripped | `nm -an binary 2>&1 \| grep "no symbols"` | Symbols stripped |

---

## Phase 6: radare2 Deep Dive

```bash
r2 -A Target.app/Target

# In r2 shell:
i          # binary info (arch, bits, endian, type)
iI         # checksec — PIE, NX, canary, RELRO, RPATH
is         # symbol list
iE         # exports
iR         # relocations
iz         # strings in data section
aaaa       # deep analysis (slow but complete)
afl        # function list
afl | grep -i auth     # find auth-related functions
afl | grep -i crypt
afl | grep -i pin
s sym._methodName   # seek to symbol
pdf                 # disassemble current function
agf                 # function call graph
pdc                 # pseudocode (if plugin installed)

# Search for hardcoded values
/ password
/x deadbeef    # hex search
```

---

## Phase 7: Objective-C Metadata Extraction

```bash
# Use nm to list all ObjC selectors
nm -gU Target.app/Target | grep " _OBJC_"

# Macho-related deep inspection with jtool2
jtool2 -d objc Target.app/Target   # ObjC segment dump
jtool2 -d swift Target.app/Target  # Swift type metadata

# Parse __objc_methnames directly
otool -s __TEXT __objc_methnames Target.app/Target | strings | grep -i auth
otool -s __TEXT __cstring Target.app/Target | strings | grep -iE "http|api|key|secret"
```

---

## Phase 8: Swift Binary Analysis

```bash
# Demangle Swift symbols
swift-demangle $(nm -a Target.app/Target | awk '{print $3}' | grep "^_\$s")

# Find Swift symbols by topic
nm Target.app/Target | grep -i "_\$s.*[Aa]uth\|[Ss]ession\|[Tt]oken"

# Check for debug/test symbols left in production binary
nm Target.app/Target | grep -i "test\|debug\|mock\|stub\|fake"

# Detect Swift reflection metadata (increases attack surface)
otool -l Target.app/Target | grep __swift5_reflect
```

---

## Phase 9: Embedded Resources & Bundles

```bash
# Configuration files often contain API keys
find Target.app/ -name "*.plist" -exec plutil -p {} \; 2>/dev/null | grep -iE "key|secret|token|url|host"
find Target.app/ -name "*.json" -exec grep -iE "apiKey|secret|token|password|endpoint" {} \;
find Target.app/ -name "*.db" -o -name "*.sqlite" | xargs -I{} sqlite3 {} ".tables"
find Target.app/ -name "*.realm"    # Realm database files
find Target.app/ -name "*.mmdb"     # MaxMind DB (reveals infrastructure)
find Target.app/ -name "*.cer" -o -name "*.der" -o -name "*.p12"  # embedded certs

# Firebase config (google-services.json equivalent for iOS)
find Target.app/ -name "GoogleService-Info.plist" -exec plutil -p {} \;
```

---

## Phase 10: Third-Party SDK Identification

```bash
# Identify SDKs in use (check for known-vulnerable versions)
ls Target.app/Frameworks/

# Common SDKs to check for known CVEs:
# - Alamofire (network), check version for TLS issues
# - Firebase (auth, storage, crash), check for data exposure
# - Braintree/Stripe (payments), check client-side key exposure  
# - Sentry/Bugsnag (crash reporting), check for sensitive data in reports
# - Amplitude/Mixpanel (analytics), check for PII in events

strings Target.app/Target | grep -E "version|Version" | grep -iE "firebase|alamofire|stripe|braintree|sentry|bugsnag"
```

---

## Output Format

Document all findings with:

1. **Binary Security Posture** — PIE, canary, encryption, stripping status
2. **Hardcoded Secrets** — All credentials, API keys, or tokens found with context
3. **Interesting Endpoints** — All URLs, API endpoints, internal hosts discovered
4. **Entitlement Risks** — Over-privileged entitlements, debuggable in prod
5. **Attack Surface Map** — URL schemes, Universal Links, exported functions, WebViews
6. **SDK Inventory** — Third-party SDKs with version and known CVEs
7. **Findings Table** — Severity, Bug Class, MASVS control, location (binary section or file), impact, remediation
