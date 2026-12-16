#!/usr/bin/env python3
"""Local integration checks for TV Time's Rust torrent clients.

Run from the Cargo workspace with Docker and Python 3.9+ available.
The image build needs package mirrors. Running clients have no network.
Every client sees only an isolated fixture and a private loopback tracker.
"""

import argparse
import hashlib
import http.cookiejar
import json
import os
from pathlib import Path
import secrets
import socketserver
import subprocess
import tempfile
import threading
import time
import urllib.request

PAYLOAD = b"local tv-time fixture\n"
DOCKERFILES = {
    "bookworm": """FROM debian:bookworm
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends transmission-daemon aria2 qbittorrent-nox deluged deluge-web netcat-openbsd && apt-get clean
RUN dpkg-query -W transmission-daemon qbittorrent-nox aria2 deluged deluge-web
""",
    "alpine": """FROM alpine:3.24
RUN apk add --no-cache transmission-daemon aria2 qbittorrent-nox busybox-extras
""",
}
COMMON = "ENV HOME=/tmp/test\nWORKDIR /tmp/test\n"


def fixture():
    tracker = b"http://127.0.0.1:1/announce"
    info = (
        b"d6:lengthi22e4:name8:test.txt12:piece lengthi16384e6:pieces20:"
        + hashlib.sha1(PAYLOAD).digest() + b"7:privatei1ee"
    )
    return b"d8:announce%d:" % len(tracker) + tracker + b"4:info" + info + b"e"


def command(kind, distro, port):
    if kind == "qbit":
        # These clients are only fed the local text fixture created above.
        qb = "qbittorrent-nox --webui-port=%d" % port
        if distro == "bookworm":
            return "printf 'y\\n' | " + qb
        return qb + " --confirm-legal-notice"
    if kind == "transmission":
        return (
            "transmission-daemon --foreground --no-portmap --no-dht --no-lpd "
            "--no-auth --download-dir /tmp/test/Downloads --port %d" % port
        )
    if kind == "aria":
        return (
            "aria2c --enable-rpc=true --dir=/tmp/test/Downloads --rpc-listen-all=false "
            "--enable-dht=false --enable-dht6=false --seed-ratio=0.0 --check-integrity=true "
            "--allow-overwrite=true --rpc-listen-port=%d" % port
        )
    if kind == "deluge":
        return (
            "deluged -d -c /tmp/test/deluge >daemon.log 2>&1 & sleep 1; "
            "deluge-web -c /tmp/test/deluge -i 127.0.0.1 -d -p %d" % port
        )
    raise ValueError(kind)


class Bridge(socketserver.ThreadingTCPServer):
    """Map one host loopback socket to one Docker loopback socket via stdin."""
    daemon_threads = True

    def __init__(self, name):
        self.name = name
        super().__init__(("127.0.0.1", 0), Stream)


class Stream(socketserver.BaseRequestHandler):
    def handle(self):
        endpoint = str(self.server.server_address[1])
        args = ["docker", "exec", "-i", self.server.name,
                "nc", "127.0.0.1", endpoint]
        with subprocess.Popen(args, stdin=self.request, stdout=self.request,
                              stderr=subprocess.DEVNULL) as child:
            try:
                child.wait(timeout=60)
            except subprocess.TimeoutExpired:
                child.terminate()


def endpoint_ready(port, kind):
    local = urllib.request.build_opener(
        urllib.request.ProxyHandler({}),
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()),
    )
    address = "http://127.0.0.1:%d/" % port

    def rpc(method, *params):
        body = json.dumps(dict(id=1, method=method, params=params)).encode()
        req = urllib.request.Request(address+"json", body,
                                     {"Content-Type": "application/json"})
        with local.open(req, timeout=3) as response:
            out = json.load(response)
            if out["error"]:
                raise RuntimeError(out["error"]["message"])
            return out["result"]

    for _ in range(40):
        try:
            if kind == "deluge":
                if rpc("auth.login", "deluge"):
                    if not rpc("web.connected"):
                        rpc("web.connect", rpc("web.get_hosts")[0][0])
                    if rpc("web.connected"):
                        return
            else:
                with local.open(address, timeout=2):
                    return
        except urllib.error.HTTPError:
            if kind != "deluge":
                return
        except (RuntimeError, OSError, IndexError):
            pass
        time.sleep(0.25)
    raise RuntimeError(f"{kind} failed to start")


def run_check(artifact, kind, distro, image, fixture_file, live=False):
    name = "tv-time-" + kind + "-" + secrets.token_hex(5)
    print(f"Testing {distro} / {kind}", flush=True)
    with Bridge(name) as bridge:
        port = bridge.server_address[1]
        webseed = kind == "aria" and distro == "alpine"
        init = ("mkdir -p seed; printf 'private transfer fixture\\n' > seed/verified.txt; "
                "busybox-extras httpd -p 127.0.0.1:8147 -h /tmp/test/seed; ") if webseed else ""
        script = (
            "set -e; mkdir -p Downloads deluge; "
            "printf 'local tv-time fixture\\n' >Downloads/test.txt; "
            + init + command(kind, distro, port)
        )
        container = subprocess.check_output([
            "docker", "run", "--network", "none", "--rm", "-d", "--name", name,
            image, "sh", "-c", script,
        ]).decode().strip()
        thread = threading.Thread(target=bridge.serve_forever, daemon=True)
        thread.start()
        try:
            endpoint_ready(port, kind)
            user, password = "", ""
            if kind == "qbit":
                logs = subprocess.check_output(["docker", "logs", container],
                                               stderr=subprocess.STDOUT).decode()
                user = "admin"
                password = next((line.split()[-1] for line in logs.splitlines()
                                 if "temporary password" in line), "adminadmin")
            elif kind == "deluge":
                password = "deluge"
            env = dict(os.environ, QA_KIND=kind, QA_USER=user, QA_PASSWORD=password,
                       QA_PORT=str(port), QA_REMOVE="1", QA_TORRENT=str(fixture_file),
                       NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
            subprocess.run([artifact, "--exact", "transfers::tests::disposable_client",
                            "--ignored"], env=env, check=True, timeout=100)
            if webseed:
                target = "/tmp/test/Downloads/verified.txt"
                subprocess.run(["docker", "exec", container, "test", "!", "-e", target], check=True)
                subprocess.run([artifact, "--exact", "integrations::live::private_index_to_payload",
                                "--ignored", "--nocapture"], env=dict(env, QA_ONLY_LOOPBACK="1"),
                               check=True, timeout=50)
                downloaded = subprocess.check_output(["docker", "exec", container, "cat", target])
                if downloaded != b"private transfer fixture\n":
                    raise RuntimeError("Downloaded payload was corrupted")
                print("Verified the newly downloaded file byte for byte.", flush=True)
            if live and kind == "qbit":
                subprocess.run([artifact, "--exact", "integrations::live::ubuntu_search_save_and_handoff",
                                "--ignored", "--nocapture"], env=dict(env, QA_ISOLATED_QBIT="1"),
                               check=True, timeout=150)
            retained = subprocess.check_output(
                ["docker", "exec", container, "cat", "/tmp/test/Downloads/test.txt"])
            if retained != PAYLOAD:
                raise RuntimeError("Queue removal changed the original bytes")
        finally:
            bridge.shutdown()
            subprocess.run(["docker", "stop", "-t", "2", container],
                           stdout=subprocess.DEVNULL, check=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--distro", choices=DOCKERFILES, default=None)
    parser.add_argument("--live-ubuntu", action="store_true",
                        help="Search public sources for pinned Ubuntu metadata on the host and verify isolated qBittorrent handoff")
    options = parser.parse_args()
    output = subprocess.check_output([
        "cargo", "test", "--locked", "--no-run", "--message-format=json",
    ]).decode().splitlines()
    tests = [json.loads(line).get("executable") for line in output]
    name = "transfers::tests::disposable_client: test"
    artifact = next(p for p in tests if p and name in subprocess.check_output(
        [p, "--list", "--ignored"]).decode().splitlines())
    with tempfile.TemporaryDirectory(prefix="tv-time-check-") as folder:
        fixture_file = Path(folder, "sample.torrent")
        fixture_file.write_bytes(fixture())
        for distro in ([options.distro] if options.distro else DOCKERFILES):
            image = "tv-time-local-check:" + secrets.token_hex(5)
            subprocess.run(["docker", "build", "-t", image, "-"],
                           input=(DOCKERFILES[distro]+COMMON).encode(), check=True)
            try:
                kinds = ["transmission", "aria", "qbit"]
                if distro == "bookworm":
                    kinds.append("deluge")
                for kind in kinds:
                    run_check(artifact, kind, distro, image, fixture_file, options.live_ubuntu)
            finally:
                subprocess.run(["docker", "image", "rm", image], check=False)


if __name__ == "__main__":
    main()
