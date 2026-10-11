---
name: ios-data-exfil
description: iOS-specific data exfiltration attack methodology. Use when hunting for data exposure across Keychain, NSUserDefaults, plist files, Core Data / SQLite, app group containers, iCloud backups, pasteboard, log files, crash reports, and screenshots on a connected iOS device or via IPA analysis.
allowed-tools:
  - Read
  - Bash
  - Grep
  - Task
---

# iOS Data Exfiltration — Complete Attack Methodology

You are an iOS security researcher hunting for data exposure bugs across every iOS storage mechanism. This covers both live-device extraction (jailbroken/Frida) and static IPA analysis.

## Target

Bundle ID or IPA: `$ARGUMENTS`

---

## Phase 1: Keychain

The Keychain is the most sensitive storage on iOS. Common bugs: overly permissive access groups, wrong protection class, accessible after first unlock when should require passcode.

### 1.1 Live Keychain Dump (Jailbroken Device)

```bash
# Via objection (easiest)
objection -g com.target.app explore
ios keychain dump
ios keychain dump --json keychain.json

# Keychain dump via keychain-dumper (on device shell)
/usr/bin/keychain-dumper
/usr/bin/keychain-dumper -a    # all items including system
```

### 1.2 Runtime Keychain Monitoring (Frida, jailed device)

```javascript
// Monitor all Keychain reads and writes
var SecItemCopyMatching = Module.findExportByName('Security', 'SecItemCopyMatching');
Interceptor.attach(SecItemCopyMatching, {
    onEnter: function(args) { this.result = args[1]; },
    onLeave: function(retval) {
        if (retval.toInt32() === 0) {
            var item = new ObjC.Object(this.result.readPointer());
            console.log('[KC]', item.toString());
        }
    }
});
```

### 1.3 Static Analysis — Check Keychain Access Control

```bash
# Grep source / headers for Keychain protection classes
grep -r "kSecAttrAccessible" . | grep -v ".git"
# Flag: kSecAttrAccessibleAlways or kSecAttrAccessibleAlwaysThisDeviceOnly
# These items are readable without the device being unlocked

# Good: kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly
# Good: kSecAttrAccessibleWhenUnlockedThisDeviceOnly

# Check for keychain-access-groups (shared across apps)
grep -r "keychain-access-groups\|com.apple.security.application-groups" . 
```

### 1.4 Keychain Backup Exposure

By default, Keychain items back up to iCloud/iTunes unless explicitly excluded.

```bash
# Flag items missing kSecAttrSynchronizable = kCFBooleanFalse
grep -r "SecItemAdd\|SecItemUpdate" . | grep -v "Synchronizable"
# Any item without explicit kSecAttrSynchronizable = kCFBooleanFalse
# may end up in iCloud Keychain and accessible from other devices
```

---

## Phase 2: NSUserDefaults

NSUserDefaults is NOT encrypted. Never store secrets here.

### 2.1 Live Dump

```bash
# Via objection
objection -g com.target.app explore
ios nsuserdefaults get all

# Via Frida
ObjC.classes.NSUserDefaults.standardUserDefaults().dictionaryRepresentation().toString()
```

### 2.2 File Path (for file browser on jailbroken device)

```bash
# Location on device:
/var/mobile/Containers/Data/Application/<UUID>/Library/Preferences/com.target.app.plist

# On macOS — extract from device backup:
find ~/Library/Application\ Support/MobileSync/Backup/ -name "*.plist" | xargs grep -l "com.target.app"

# Read plist
plutil -p /path/to/com.target.app.plist
```

### 2.3 Static Check

```bash
grep -r "UserDefaults\|NSUserDefaults" . | grep -iE "password|token|secret|key|ssn|dob|credit"
```

---

## Phase 3: Plist Files

App configuration plists, cached data, and cookies are often unencrypted.

```bash
# On jailbroken device / extracted sandbox:
find /var/mobile/Containers/Data/Application/<UUID>/ -name "*.plist" | while read f; do
    echo "=== $f ==="; plutil -p "$f" 2>/dev/null
done

# Key locations:
# Library/Preferences/       — NSUserDefaults plists
# Library/Cookies/           — HTTP cookies (may contain auth cookies!)
# Library/Caches/            — Cached HTTP responses (may contain tokens)
# Documents/                 — User documents (may contain exports)

# Look for auth tokens in cookies
plutil -p /var/mobile/Containers/Data/Application/<UUID>/Library/Cookies/Cookies.binarycookies
# Use: BinaryCookieReader.py to parse binary cookies format

python3 BinaryCookieReader.py \
  /var/mobile/Containers/Data/Application/<UUID>/Library/Cookies/Cookies.binarycookies
```

---

## Phase 4: SQLite / Core Data

```bash
# Find all SQLite databases in the app sandbox
find /var/mobile/Containers/Data/Application/<UUID>/ -name "*.sqlite" -o -name "*.db"

# Dump schema and data
sqlite3 /path/to/database.sqlite ".tables"
sqlite3 /path/to/database.sqlite ".schema"
sqlite3 /path/to/database.sqlite "SELECT * FROM users LIMIT 100;"
sqlite3 /path/to/database.sqlite "SELECT * FROM messages LIMIT 100;"

# Core Data — find the main persistent store
find . -name "*.sqlite" | xargs grep -l "Z_VERSION"  # Core Data marker
# Core Data tables are prefixed with 'Z': ZUSERS, ZMESSAGES, etc.

# Look for PII, tokens, or cleartext passwords
sqlite3 database.sqlite "SELECT name FROM sqlite_master WHERE type='table';" | while read t; do
    echo "=== Table: $t ==="; sqlite3 database.sqlite "SELECT * FROM $t LIMIT 5;"
done
```

---

## Phase 5: App Group Containers

App groups allow multiple apps (incl. extensions) to share data. If one extension is less secure, it's an exfil path.

```bash
# App group container location:
/var/mobile/Containers/Shared/AppGroup/<UUID>/

# List all shared containers
find /var/mobile/Containers/Shared/ -maxdepth 2 -name "*.sqlite" -o -name "*.plist"

# Check entitlements for groups this app can access:
codesign -d --entitlements :- Target.app/Target | grep "application-groups" -A10
```

---

## Phase 6: Caches & Temp Files

```bash
# HTTP response cache (NSURLCache — stores HTTPS responses unencrypted by default!)
find /var/mobile/Containers/Data/Application/<UUID>/Library/Caches/ -name "Cache.db"
sqlite3 Cache.db "SELECT request_key, data FROM cfurl_cache_response LIMIT 10;"
# This can contain API responses with auth tokens, PII, session data

# NSURLCache static check — should be zeroed for sensitive apps
grep -r "NSURLCache\|URLCache" . | grep -v ".git"
# Flag: no explicit sharedURLCache = NSURLCache(memoryCapacity:0, diskCapacity:0, directory:nil)

# Temporary files (autocomplete, snapshots)
find /var/mobile/Containers/Data/Application/<UUID>/tmp/ -type f
find /var/mobile/Containers/Data/Application/<UUID>/Library/Caches/Snapshots/ -type f
# App switcher screenshots stored here — may show sensitive UI screens
```

---

## Phase 7: Log Files & Crash Reports

```bash
# iOS system log — NSLog output visible without jailbreak on debug builds
idevicesyslog -u UDID | grep com.target.app

# iOS 16+ — `log` tool from macOS
log stream --device --predicate 'subsystem == "com.target.app"'

# Crash reports
find /var/mobile/Library/Logs/CrashReporter/ -name "*.ips" | while read f; do
    cat "$f" | grep -iE "token|password|secret|key|ssn"
done

# Static check: NSLog/print with sensitive data (should be stripped in release)
grep -r "NSLog\|print(\|debugPrint" . | grep -iE "password|token|secret|key|ssn"
grep -r "os_log\|Logger\|Logger(" . | grep -iE "password|token|secret"
```

---

## Phase 8: iCloud / iTunes Backup Analysis

```bash
# Enable backup for app (flag if app is improperly excluding sensitive data):
# NSFileProtectionNone + backup exclusion missing = data backed up unencrypted

# Extract backup (unencrypted) using idevicebackup2
idevicebackup2 backup --full /tmp/backup/ -u UDID

# Parse backup with iMazing or manually:
# Backup files are named by SHA-1 hash of domain+filepath
# Use tools like iPhone Backup Extractor or backup_tool.py

# Find target app data in backup
find /tmp/backup/ -name "Manifest.db"
sqlite3 Manifest.db "SELECT * FROM Files WHERE domain LIKE '%com.target.app%';"

# Check file protection classes in static analysis
grep -r "NSFileProtection\|NSURLFileProtectionKey" . | grep -iE "None\|CompleteUntilFirstUserAuthentication"
# Flag: NSFileProtectionNone — file is ALWAYS accessible, even when device locked
# Acceptable: NSFileProtectionCompleteUnlessOpen
# Best: NSFileProtectionComplete (inaccessible when device locked)
```

---

## Phase 9: Pasteboard (Clipboard) Leakage

```bash
# Monitor clipboard via Frida
Interceptor.attach(ObjC.classes.UIPasteboard['- string'].implementation, {
    onLeave: function(retval) {
        if (retval && !retval.isNull()) {
            var str = ObjC.Object(retval).toString();
            if (str.length > 0) console.log('[Pasteboard]', str);
        }
    }
});

# Static check: what gets put on the general pasteboard?
grep -r "UIPasteboard\|generalPasteboard" . | grep -iE "setString\|setValue\|setObject"
# All apps on the device can read UIPasteboard.general since iOS 14
# (with a user-visible banner, but still accessible)

# Flag: writing tokens, passwords, auth codes to general pasteboard
```

---

## Phase 10: Screenshots & App Switcher

```bash
# App switcher screenshots are stored in:
/var/mobile/Containers/Data/Application/<UUID>/Library/Caches/Snapshots/

# Static check — sensitive screens should call:
# iOS: self.view.layer.allowsGroupOpacity = false
#       OR secure view overlay on applicationWillResignActive:

grep -r "applicationWillResignActive\|sceneWillDeactivate" . | head -20
# Check that sensitive VC covers content with FLAG_SECURE equivalent:
grep -r "allowsGroupOpacity\|blurEffect\|overlay\|secureContent" .
```

---

## Output Format

For each data exposure finding:

| Field | Detail |
|-------|--------|
| Storage Mechanism | Keychain / UserDefaults / SQLite / Cache / Plist / Clipboard |
| Data Exposed | Exact fields: tokens, PII, credentials, etc. |
| Protection Class | e.g. NSFileProtectionNone (bad) vs Complete (good) |
| Backup Risk | Is data included in unencrypted iCloud/iTunes backup? |
| MASVS Control | MASVS-STORAGE-1, MASVS-STORAGE-2, MASVS-PRIVACY-x |
| MASTG Test | e.g. MASTG-TEST-0051 |
| Severity | Critical if auth tokens; High if PII; Medium if metadata |
| PoC | Exact command or Frida script to reproduce |
| Remediation | Specific API fix with code example |
