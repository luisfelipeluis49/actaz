#!/usr/bin/env python3
"""F0 (#258): capture real Inertia page objects from the Rust app running against a scratch database.

Usage: python3 scripts/migration/capture_inertia.py BASE_URL ROUTES.json OUT.json
Logs in as the seeded demo administrator, then GETs every parameter-free GET route with `X-Inertia: true`
and stores the page object (component, props, url, version) or the HTTP status. Also records the
validation-error payload (a bad login) and a flash message (a successful password-less POST is not needed:
`status` is read from the shared props after a redirect that sets it, when one is found).
Output is sorted by URL so reruns on the same database are comparable. Not for production data.
"""
import http.cookiejar
import json
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

ACCEPT = "text/html, application/xhtml+xml"


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a, **k):
        return None


class Client:
    def __init__(self, base):
        self.base = base
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar), NoRedirect)

    def xsrf(self):
        return next((urllib.parse.unquote(c.value) for c in self.jar if c.name == "XSRF-TOKEN"), "")

    def call(self, method, path, body=None):
        headers = {"X-Inertia": "true", "Accept": ACCEPT, "X-XSRF-TOKEN": self.xsrf()}
        data = None
        if body is not None:
            data, headers["Content-Type"] = json.dumps(body).encode(), "application/json"
        req = urllib.request.Request(self.base + path, data=data, method=method, headers=headers)
        try:
            resp = self.opener.open(req, timeout=180)
        except urllib.error.HTTPError as err:
            resp = err
        raw = resp.read().decode("utf-8", "replace")
        return resp.status, dict(resp.headers), raw


def parse(raw):
    try:
        return json.loads(raw)
    except ValueError:
        return None


def login(client, email, password):
    client.call("GET", "/login")
    return client.call("POST", "/login", {"email": email, "password": password})


def capture(client, routes):
    pages = {}
    for r in routes:
        if "GET" not in r["methods"] or "{" in r["uri"] or "Authenticate" not in " ".join(r["middleware"]):
            continue
        status, headers, raw = client.call("GET", r["uri"])
        page = parse(raw) if status == 200 else None
        if page and "component" in page:
            pages[r["uri"]] = {"status": status, "page": page}
        else:
            pages[r["uri"]] = {"status": status, "location": headers.get("Location") or headers.get("location")}
    return dict(sorted(pages.items()))


def probes(client):
    """Flash, validation and JSON-422 probes (all on the throwaway scratch database)."""
    st, hd, _ = client.call("PATCH", "/adm/lead-distribution", {"enabled": True})
    flash = client.call("GET", ((hd.get("location") or "/adm/users")).replace(client.base, ""))
    st2, hd2, _ = client.call("PATCH", "/adm/lead-distribution", {})
    invalid = client.call("GET", (hd2.get("location") or "/adm/users").replace(client.base, ""))
    json_req = urllib.request.Request(client.base + "/adm/lead-distribution", data=b"{}", method="PATCH", headers={
        "Accept": "application/json", "Content-Type": "application/json", "X-XSRF-TOKEN": client.xsrf()})
    try:
        jr = client.opener.open(json_req, timeout=180)
    except urllib.error.HTTPError as err:
        jr = err
    page = lambda t: (parse(t[2]) or {})
    return {"flash_status": {"write_status": st, "write_location": hd.get("location"),
                             "status_prop": page(flash).get("props", {}).get("status"),
                             "top_level_keys": sorted(page(flash).keys())},
            "validation_inertia": {"write_status": st2, "location": hd2.get("location"),
                                   "errors_prop": page(invalid).get("props", {}).get("errors")},
            "validation_json": {"status": jr.status, "body": parse(jr.read().decode())}}


def main(base, routes_path, out):
    routes = json.load(open(routes_path))
    client = Client(base)
    bad = login(client, "admin@gammarogoncalves.com.br", "wrong-password")
    bad_follow = client.call("GET", "/login")
    status, headers, _ = login(client, "admin@gammarogoncalves.com.br", "password")
    result = {"login_failure": {"status": bad[0], "location": bad[1].get("Location") or bad[1].get("location"),
                                "followed": parse(bad_follow[2])},
              "login_success": {"status": status, "location": headers.get("Location") or headers.get("location")},
              "probes": probes(client), "pages": capture(client, routes)}
    json.dump(result, open(out, "w"), indent=1, ensure_ascii=False, sort_keys=False)
    ok = sum(1 for p in result["pages"].values() if "page" in p)
    print(f"captured {ok} pages of {len(result['pages'])} parameter-free authenticated GET routes")


main(*sys.argv[1:4])
