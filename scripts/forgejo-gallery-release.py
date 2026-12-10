#!/usr/bin/env python3
"""Attach the Gallery APK and checksum to the Forgejo release for a Woodpecker tag."""

import json
import os
from pathlib import Path
import subprocess
from urllib.parse import quote, urlencode


def main():
    token = os.environ.get("FORGEJO_TOKEN")
    if not token:
        raise SystemExit("Missing forgejo_token")

    tag = os.environ["CI_COMMIT_TAG"]
    forge = os.environ["CI_FORGE_URL"].rstrip("/")
    repo = os.environ["CI_REPO"]
    api = f"{forge}/api/v1/repos/{repo}/releases"
    apk = Path("dist") / f"deltaui-gallery-{tag}.apk"
    files = (apk, apk.with_suffix(".apk.sha256"))
    for file in files:
        if not file.is_file():
            raise SystemExit(f"Missing release asset: {file}")

    def request(method, url, *args, allow_missing=False):
        response = subprocess.run(
            [
                "curl", "--silent", "--show-error", "--request", method,
                "--header", f"Authorization: token {token}",
                "--write-out", "\n%{http_code}", *args, url,
            ],
            stdout=subprocess.PIPE,
            text=True,
        )
        if response.returncode:
            raise SystemExit(f"Forgejo request failed: {method} {url}")
        body, status = response.stdout.rsplit("\n", 1)
        if status == "404" and allow_missing:
            return None
        if not status.startswith("2"):
            raise SystemExit(f"Forgejo returned HTTP {status} for {method} {url}: {body}")
        return json.loads(body) if body else None

    release = request("GET", f"{api}/tags/{quote(tag, safe='')}", allow_missing=True)
    if release is None:
        release = request(
            "POST", api, "--header", "Content-Type: application/json", "--data", json.dumps({
                "tag_name": tag,
                "name": f"DeltaUI {tag}",
                "body": "Android APK of the DeltaUI Gallery for arm64 devices.",
            }),
        )

    assets_url = f'{api}/{release["id"]}/assets'
    assets = {asset["name"]: asset["id"] for asset in request("GET", assets_url)}
    for file in files:
        if file.name in assets:
            request("DELETE", f"{assets_url}/{assets[file.name]}")
        query = urlencode({"name": file.name})
        request("POST", f"{assets_url}?{query}", "--form", f"attachment=@{file}")
        print(f"Attached {file.name} to {tag}")


if __name__ == "__main__":
    main()
