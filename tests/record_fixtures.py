"""Record the Python service's API as fixtures for the Rust port to match.

Run from the repository root with the Python packages of Debian 13:

    python tests/record_fixtures.py

Writes tests/fixtures/{api,checksums,roles}.json. Commands are the stand-ins in
tests/fixtures/bin. `{PORT}` in the fixtures is the fake sleeper's port.
"""
from __future__ import annotations

import json
import os
import shutil
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

sys.path.insert(0, ".")
import sleep_manager as sm  # noqa: E402
from sleep_manager import state_machine as sm_state  # noqa: E402
from sleep_manager.config_checksum import compute_config_checksum  # noqa: E402

OUT = Path("tests/fixtures")
BIN = "tests/fixtures/bin"
KEY = {"X-API-Key": "test-key"}
JSON = {**KEY, "Content-Type": "application/json"}
FLASK_KEYS_KEPT = {"COMMON", "WAKER", "SLEEPER", "config_checksum"}

clock = [1_000_000.0]
identity = ["waker", "waker.example.com"]
sm_state.time = type("T", (), {"time": staticmethod(lambda: clock[0])})
sm.socket = type(
    "S", (), {"gethostname": staticmethod(lambda: identity[0]), "getfqdn": staticmethod(lambda: identity[1])}
)
sm._start_heartbeat_sender = lambda app: None


def config(drop=(), **changes) -> str:
    """The test config, without the `drop` keys and with `section__key` changes."""
    data = {
        "common": {
            "domain": '"1"',
            "port": "{PORT}",
            "default_request_timeout": "1",
            "api_key": '"test-key"',
            "heartbeat_interval": "60",
            "wake_timeout": "120",
            "heartbeat_miss_threshold": "3",
        },
        "waker": {"name": '"waker"', "wol_exec": f'"{BIN}/etherwake"'},
        "sleeper": {
            "name": '"127.0.0"',
            "mac_address": '"aa:bb:cc:dd:ee:ff"',
            "systemctl_command": f'"{BIN}/systemctl"',
            "suspend_verb": '"suspend"',
            "status_verb": '"is-system-running"',
        },
    }
    for key, value in changes.items():
        section, _, name = key.partition("__")
        data[section][name] = value
    for key in drop:
        section, _, name = key.partition("__")
        del data[section][name]
    return "\n".join(f"[{s}]\n" + "".join(f"{k} = {v}\n" for k, v in keys.items()) for s, keys in data.items())


def on_sleeper(drop=(), **changes) -> str:
    return config(drop, **{"sleeper__name": '"sleeper"', "common__port": "51339", **changes})


def on_waker(drop=(), **changes) -> str:
    return config(drop, **{"common__port": "51339", **changes})


def req(method, path, headers=None, body=None):
    return {"method": method, "path": path, "headers": headers or {}, "body": body}


def get(path, headers=KEY):
    return req("GET", path, headers)


def beat(body, headers=JSON):
    return req("POST", "/waker/heartbeat", headers, body)


def advance(seconds):
    """Move the clock, then run the timeout check."""
    return {"advance": seconds}


STATUS = get("/waker/status")
WAKE = get("/waker/wake")
SUSPEND = get("/waker/suspend")
CHECKSUM = "{CHECKSUM}"

ROUTES_WAKER = ["/", "/health", "/waker/config", "/waker/wake", "/waker/suspend", "/waker/status", "/waker/heartbeat"]
ROUTES_SLEEPER = ["/", "/health", "/sleeper/config", "/sleeper/status", "/sleeper/suspend"]


def every_method(paths):
    return [req(m, p, KEY) for p in paths for m in ("HEAD", "OPTIONS", "POST", "PUT", "DELETE", "GET")]


SCENARIOS = [
    dict(name="waker: every route and method", config=on_waker(), steps=every_method(ROUTES_WAKER)),
    dict(name="sleeper: every route and method", role="sleeper", config=on_sleeper(), steps=every_method(ROUTES_SLEEPER)),
    dict(
        name="waker: not found",
        config=on_waker(),
        steps=[get(p) for p in ("/nope", "/health/", "/waker", "/waker/", "/waker/status/", "/Waker/status", "/sleeper/config", "/sleeper/status")],
    ),
    dict(name="sleeper: not found", role="sleeper", config=on_sleeper(), steps=[STATUS, WAKE, beat("{}")]),
    dict(
        name="waker: api key",
        config=on_waker(),
        steps=[
            get(p, h)
            for p in ("/", "/health", "/waker/status", "/waker/wake", "/waker/config", "/waker/suspend")
            for h in ({}, {"X-API-Key": ""}, {"X-API-Key": "wrong"}, {"x-api-key": "test-key"})
        ]
        + [beat("{}", {}), req("POST", "/waker/status", {}), req("OPTIONS", "/waker/status", {}), STATUS],
    ),
    dict(name="waker: no api_key", config=on_waker(["common__api_key"]), steps=[get("/health"), STATUS, get("/waker/status", {"X-API-Key": ""})]),
    dict(name="waker: numeric api_key", config=on_waker(common__api_key="5"), steps=[get("/waker/status", {"X-API-Key": "5"})]),
    dict(
        name="waker: heartbeat bodies",
        config=on_waker(),
        steps=[
            s
            for body, headers in [
                ('{"checksum": "' + CHECKSUM + '"}', JSON),
                ('{"checksum": "x"}', JSON),
                ('{"checksum": null}', JSON),
                ('{"checksum": {"a": 1}}', JSON),
                ("{}", JSON),
                ("null", JSON),
                ("0", JSON),
                ('""', JSON),
                ("[]", JSON),
                ("false", JSON),
                ("{bad", JSON),
                ("", JSON),
                ("[1]", JSON),
                ('"s"', JSON),
                ("5", JSON),
                ("true", JSON),
                ('{"checksum": "' + CHECKSUM + '"}', KEY),
                ('{"checksum": "' + CHECKSUM + '"}', {**KEY, "Content-Type": "text/plain"}),
                ('{"checksum": "' + CHECKSUM + '"}', {**KEY, "Content-Type": "application/json; charset=utf-8"}),
                ('{"checksum": "' + CHECKSUM + '"}', {**KEY, "Content-Type": "application/x+json"}),
            ]
            for s in (beat(body, headers), STATUS)
        ],
    ),
    dict(name="waker: a list heartbeat still turns it on", config=on_waker(), steps=[STATUS, beat("[1]"), STATUS]),
    dict(
        name="waker: wake, then time out, then retry",
        config=on_waker(),
        steps=[WAKE, advance(119), STATUS, advance(1), STATUS, WAKE, advance(100), WAKE, advance(100), STATUS, beat("{}"), STATUS],
    ),
    dict(
        name="waker: missed heartbeats",
        config=on_waker(),
        steps=[beat("{}"), WAKE, advance(180), STATUS, advance(1), STATUS, beat("{}"), STATUS],
    ),
    dict(
        name="waker: suspend holds heartbeats off for two intervals",
        config=on_waker(["common__default_request_timeout"]),
        steps=[beat("{}"), SUSPEND, STATUS, advance(119), beat("{}"), STATUS, advance(1), beat("{}"), STATUS],
    ),
    dict(
        name="waker: wake ends the suspend window",
        config=on_waker(["common__default_request_timeout"]),
        steps=[SUSPEND, WAKE, beat("{}"), STATUS],
    ),
    dict(name="waker: etherwake fails", config=on_waker(sleeper__mac_address='"ff:ff:ff:ff:ff:ff"'), steps=[WAKE, STATUS]),
    dict(name="waker: wake without sudo", commands=False, config=on_waker(), steps=[WAKE, STATUS, get("/health")]),
    *[
        dict(name=f"waker: no {key}", config=on_waker([key]), steps=[WAKE, get("/health"), get("/waker/config")])
        for key in ("sleeper__name", "sleeper__mac_address", "waker__wol_exec")
    ],
    dict(name="waker: no sleeper section", config=on_waker().split("[sleeper]")[0], steps=[WAKE, get("/health"), SUSPEND]),
    dict(name="waker: text values in health", config=on_waker(common__heartbeat_interval='"30"'), steps=[get("/health")]),
    *[
        dict(name=f"waker: suspend, no {key}", config=on_waker([key]), steps=[SUSPEND])
        for key in ("common__domain", "common__port", "sleeper__name", "common__default_request_timeout")
    ],
    dict(name="waker: suspend, text timeout", config=on_waker(common__default_request_timeout='"4"'), steps=[SUSPEND]),
    dict(name="waker: suspend, nothing listening", config=on_waker(common__port="1"), steps=[SUSPEND]),
    dict(name="waker: suspend, unknown name", config=on_waker(sleeper__name='"no-such-host"', common__domain='"invalid"'), steps=[SUSPEND]),
    *[
        dict(name=f"waker: suspend, sleeper answers {name}", config=config(), upstream=up, steps=[SUSPEND])
        for name, up in {
            "ok": dict(status=200, body='{"op": "suspend", "z": [1, 2.50, 1e20, null, true], "a": {"é": "日本 \\ud83d\\ude00"}}\n'),
            "401": dict(status=401, body='{"error": {"type": "SleepManagerError"}}'),
            "500": dict(status=500, body="boom"),
            "404 without a body": dict(status=404, body=""),
            "408": dict(status=408, body="late"),
            "no JSON": dict(status=200, body="<html>"),
            "nothing": dict(status=200, body=""),
            "a redirect": dict(status=302, body="", location="/elsewhere"),
            "too slowly": dict(status=200, body="{}", delay=4),
        }.items()
    ],
    dict(name="sleeper: degraded", role="sleeper", config=on_sleeper(sleeper__status_verb='"degraded"'), steps=[get("/sleeper/status")]),
    dict(
        name="sleeper: missing systemctl",
        role="sleeper",
        config=on_sleeper(sleeper__systemctl_command='"/nonexistent/systemctl"'),
        steps=[get("/sleeper/status"), get("/sleeper/suspend")],
    ),
    dict(name="sleeper: suspend without sudo", role="sleeper", commands=False, config=on_sleeper(), steps=[get("/sleeper/suspend"), get("/health")]),
    *[
        dict(name=f"sleeper: no {key}", role="sleeper", config=on_sleeper([key]), steps=[get("/sleeper/status"), get("/sleeper/suspend"), get("/health")])
        for key in ("sleeper__systemctl_command", "sleeper__suspend_verb", "sleeper__status_verb")
    ],
    dict(
        name="sleeper: config with other values",
        role="sleeper",
        config=on_sleeper(common__extra='["a", 1.0, {b = "é"}]', common__wake_timeout='"soon"', common__heartbeat_interval="true"),
        steps=[get("/sleeper/config"), get("/health")],
    ),
    dict(
        name="sleeper: uppercase config",
        role="sleeper",
        config=on_sleeper().replace("[common]", "[COMMON]").replace("api_key", "API_KEY").replace("[sleeper]", "[SLEEPER]"),
        steps=[get("/sleeper/config"), get("/health")],
    ),
]


class Upstream(BaseHTTPRequestHandler):
    answer: dict = {}

    def log_message(self, *args):
        pass

    def do_GET(self):  # noqa: N802
        a = self.answer
        if self.path == "/elsewhere":
            a = dict(status=200, body='{"moved": true}')
        threading.Event().wait(a.get("delay", 0))
        body = a["body"].encode()
        try:
            self.send_response(a["status"])
            if "location" in a:
                self.send_header("Location", a["location"])
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except OSError:
            pass


def record_api(work: Path) -> list[dict]:
    server = HTTPServer(("127.0.0.1", 0), Upstream)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    port = str(server.server_port)
    bare = work / "bare"
    bare.mkdir()
    for tool in ("which", "test", "sh"):
        (bare / tool).symlink_to(shutil.which(tool))

    recorded = []
    for scenario in SCENARIOS:
        role = scenario.get("role", "waker")
        identity[:] = [role, f"{role}.example.com"]
        clock[0] = 1_000_000.0
        os.environ["PATH"] = f"{BIN}:/usr/bin:/bin" if scenario.get("commands", True) else str(bare)
        path = work / "config.toml"
        path.write_text(scenario["config"].replace("{PORT}", port))
        os.environ[sm.CONFIG_ENV_VAR] = str(path)
        Upstream.answer = scenario.get("upstream", {})
        app = sm.create_app()
        checksum = app.extensions["config_checksum"]
        client = app.test_client()
        steps = []
        for step in scenario["steps"]:
            if "advance" in step:
                clock[0] += step["advance"]
                app.extensions["state_machine"].check_timeouts()
                steps.append(step)
                continue
            body = step["body"].replace(CHECKSUM, checksum) if step["body"] is not None else None
            r = client.open(step["path"], method=step["method"], headers=step["headers"], data=body)
            text = r.get_data(as_text=True)
            if step["method"] == "GET" and step["path"] == "/sleeper/config" and r.status_code == 200:
                # Flask's own settings are not part of the API.
                kept = {k: v for k, v in json.loads(text).items() if k in FLASK_KEYS_KEPT}
                text = json.dumps(kept, sort_keys=True, separators=(",", ":")) + "\n"
            # The checksum covers the port, so it differs between runs.
            volatile = "{PORT}" in scenario["config"]
            answer = {"status": r.status_code, "content_type": r.headers["Content-Type"], "body": text.replace(port, "{PORT}") if volatile else text}
            if "Allow" in r.headers:
                answer["allow"] = sorted(r.headers["Allow"].split(", "))
            steps.append({**step, "body": body, "answer": answer})
        recorded.append({**scenario, "role": role, "commands": scenario.get("commands", True), "steps": steps})
    return recorded


CHECKSUM_CONFIGS = [
    Path("config/sleep-manager-config.toml.example").read_text(),
    "",
    "[COMMON]\nAPI_KEY = 'k'\n[waker]\nName = 'w'\n",
    "[common]\nx = ['é', '日本', '😀', \"\\u0001\\t\\n\\r\\b\\f\\\\\\\"/\\u007f\"]\n'ключ' = 1\n",
    "[common]\nx = [0.0, -0.0, 1.0, 0.1, 1e15, 1e16, 1.5e16, 123456789012345680.0, 1e-4, 1e-5, 1.5e-7, 1e22, 1e100, 5e-324, 1.7976931348623157e308, 3.05]\n",
    "[common]\nx = [true, false, 9223372036854775807, -5, [], {}, {b = 1, a = {}}, [[1], ['a']]]\n",
    "unused = 1\n[common]\nport = 51339\n[other]\nx = 1\n",
]


def record_checksums() -> list[dict]:
    out = []
    for text in CHECKSUM_CONFIGS:
        data = sm.tomllib.loads(text)
        sections = [sm._normalize_section(data, s) for s in ("common", "waker", "sleeper")]
        out.append({"config": text, "checksum": compute_config_checksum(*sections)})
    return out


def record_roles() -> list[dict]:
    out = []
    for hostname, fqdn in [
        ("alpha", "alpha"),
        ("ALPHA", "alpha.example.com"),
        ("alpha.example.com", "alpha.example.com"),
        ("box", "beta.example.com"),
        ("gamma", "gamma"),
        ("localhost", "localhost"),
    ]:
        for domain in ("example.com", "local", None):
            for waker, sleeper in [("alpha", "beta"), ("Beta", "Alpha.Example.com"), ("alpha", "alpha"), (None, "gamma"), ("", "beta.example.com")]:
                identity[:] = [hostname, fqdn]
                common = {"domain": domain} if domain else {}
                try:
                    role = sm._resolve_role(common, {"name": waker} if waker is not None else {}, {"name": sleeper})
                except sm.ConfigurationError:
                    role = None
                out.append(dict(hostname=hostname, fqdn=fqdn, domain=domain, waker=waker, sleeper=sleeper, role=role))
    return out


def write(name: str, data: list[dict]) -> None:
    (OUT / name).write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        write("api.json", record_api(Path(work)))
    write("checksums.json", record_checksums())
    write("roles.json", record_roles())
