#!/usr/bin/env python3
"""Generates a fresh Ed25519 keypair for signing Vidu's `latest.json` update manifest.

Run this ONCE locally on a trusted machine:
  python scripts/generate-updater-keypair.py

Then:
  1. Save the PRIVATE KEY strictly into GitHub Repository Secret:
       VIDU_UPDATER_PRIVATE_KEY
     (Do NOT commit it or paste it into any file, issue, or chat!)
  2. Save the PUBLIC KEY into GitHub Repository Variable (or Secret):
       VIDU_UPDATER_PUBLIC_KEY
     CI bakes it directly into Vidu builds at compile time.
"""

import base64
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding, NoEncryption, PrivateFormat, PublicFormat


def main() -> None:
    sk = Ed25519PrivateKey.generate()
    pk = sk.public_key()

    sk_raw = sk.private_bytes(Encoding.Raw, PrivateFormat.Raw, NoEncryption())
    pk_raw = pk.public_bytes(Encoding.Raw, PublicFormat.Raw)

    sk_b64 = base64.b64encode(sk_raw).decode("ascii")
    pk_b64 = base64.b64encode(pk_raw).decode("ascii")

    print("=== VIDU UPDATER ED25519 KEYPAIR (DO NOT COMMIT PRIVATE KEY) ===")
    print()
    print("GitHub Actions Secret -> VIDU_UPDATER_PRIVATE_KEY:")
    print(sk_b64)
    print()
    print("GitHub Repository Variable -> VIDU_UPDATER_PUBLIC_KEY:")
    print(pk_b64)
    print()
    print("Verification tip: keep the private key ONLY in GitHub Secrets / offline backup.")


if __name__ == "__main__":
    main()
