#!/usr/bin/env python3
"""Builds `latest.json` (and signs `latest.json.sig` with Ed25519) for a Vidu release.

Environment variables:
  VIDU_UPDATER_PRIVATE_KEY  (required to sign) Base64 or hex 32-byte Ed25519 raw seed.
"""

import argparse
import base64
import datetime
import hashlib
import json
import os
import sys
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

REPO = "Zhivar84/vidu"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(65536):
            h.update(chunk)
    return h.hexdigest()


def decode_key_32(raw: str) -> bytes:
    s = raw.strip()
    if len(s) == 64 and all(c in "0123456789abcdefABCDEF" for c in s):
        return bytes.fromhex(s)
    data = base64.b64decode(s)
    if len(data) != 32:
        raise ValueError(f"Expected 32-byte Ed25519 private seed, got {len(data)} bytes")
    return data


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True, help="Release semver without leading v, e.g. 0.3.1")
    ap.add_argument("--notes", default="", help="Release notes text or path via --notes-file")
    ap.add_argument("--notes-file", type=Path, help="Optional UTF-8 file containing release notes")
    ap.add_argument("--dist-dir", type=Path, default=Path("dist"))
    ap.add_argument("--out-dir", type=Path, default=Path("dist"))
    ap.add_argument("--require-signature", action="store_true")
    ap.add_argument("--verify-public-key", default="", help="Optional base64/hex Ed25519 public key to verify keypair match")
    args = ap.parse_args()

    ver = args.version.lstrip("vV").strip()
    tag = f"v{ver}"
    notes = args.notes
    if args.notes_file and args.notes_file.is_file():
        notes = args.notes_file.read_text(encoding="utf-8")

    candidates = [
        ("windows", "x64", "installer", f"Vidu-{ver}-Setup-x64.exe"),
        ("windows", "x64", "portable", f"Vidu-{ver}-Portable-x64.zip"),
        ("linux", "x64", "installer", "vidu-linux-x64.deb"),
        ("linux", "x64", "portable", "vidu-linux-x64.tar.gz"),
        ("android", "universal", "installer", "vidu-android-universal.apk"),
    ]

    assets = []
    sha_lines = []
    for platform, arch, kind, fname in candidates:
        p = args.dist_dir / fname
        if p.is_file():
            digest = sha256_file(p)
            size = p.stat().st_size
            assets.append(
                {
                    "platform": platform,
                    "arch": arch,
                    "kind": kind,
                    "filename": fname,
                    "url": f"https://github.com/{REPO}/releases/download/{tag}/{fname}",
                    "size": size,
                    "sha256": digest,
                }
            )
            sha_lines.append(f"{digest}  {fname}")

    if not assets:
        print("error: no matching release assets found in", args.dist_dir, file=sys.stderr)
        return 1

    manifest = {
        "version": ver,
        "published_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "notes": notes.strip(),
        "release_url": f"https://github.com/{REPO}/releases/tag/{tag}",
        "assets": assets,
    }

    args.out_dir.mkdir(parents=True, exist_ok=True)
    manifest_path = args.out_dir / "latest.json"
    manifest_bytes = json.dumps(manifest, ensure_ascii=False, indent=2).encode("utf-8") + b"\n"
    manifest_path.write_bytes(manifest_bytes)

    sums_path = args.out_dir / "SHA256SUMS.txt"
    sums_path.write_text("\n".join(sha_lines) + "\n", encoding="utf-8")
    print(f"Wrote {manifest_path} ({len(assets)} assets) and {sums_path}")

    sk_env = os.environ.get("VIDU_UPDATER_PRIVATE_KEY", "").strip()
    if not sk_env:
        msg = "VIDU_UPDATER_PRIVATE_KEY secret not set; latest.json.sig NOT generated (signature verification remains strictly enforced)."
        if args.require_signature:
            print(f"error: {msg}", file=sys.stderr)
            return 2
        print(f"warning: {msg}", file=sys.stderr)
        return 0

    sk = Ed25519PrivateKey.from_private_bytes(decode_key_32(sk_env))
    sig = sk.sign(manifest_bytes)
    sig_b64 = base64.b64encode(sig).decode("ascii")

    # Verify the derived public key matches VIDU_UPDATER_PUBLIC_KEY when supplied.
    pk_expected = args.verify_public_key.strip() or os.environ.get("VIDU_UPDATER_PUBLIC_KEY", "").strip()
    if pk_expected:
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
        pk_bytes = decode_key_32(pk_expected)
        pk = Ed25519PublicKey.from_public_bytes(pk_bytes)
        pk.verify(sig, manifest_bytes)
        print("Verified Ed25519 signature matches VIDU_UPDATER_PUBLIC_KEY.")
    elif args.require_signature:
        print("error: VIDU_UPDATER_PUBLIC_KEY is required alongside --require-signature to verify keypair match.", file=sys.stderr)
        return 3

    sig_path = args.out_dir / "latest.json.sig"
    sig_path.write_text(sig_b64 + "\n", encoding="utf-8")
    print(f"Signed {sig_path} with Ed25519 (private key never printed).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
