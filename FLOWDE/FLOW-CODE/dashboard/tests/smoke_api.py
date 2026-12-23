import json
import os
import pathlib
import tempfile
import unittest
import urllib.error
import urllib.parse
import urllib.request


ROOT = pathlib.Path(__file__).resolve().parents[2]
BASE_URL = os.environ.get("FLOWCODE_DASHBOARD_URL", "http://127.0.0.1:3000")


def request(path, *, headers=None, data=None, method=None):
    req = urllib.request.Request(
        BASE_URL + path, headers=headers or {}, data=data, method=method
    )
    try:
        with urllib.request.urlopen(req, timeout=10) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        return error.code, error.read()


class DashboardApiSmokeTests(unittest.TestCase):
    def test_info_and_file_listing_are_repository_scoped(self):
        status, body = request("/api/info")
        self.assertEqual(status, 200)
        info = json.loads(body)
        self.assertEqual(info["repo"]["localPath"], ".")
        self.assertNotEqual(info["toolchain"]["rustc"], "Unavailable")
        self.assertNotEqual(info["toolchain"]["cargo"], "Unavailable")

        status, body = request("/api/files")
        self.assertEqual(status, 200)
        paths = {entry["path"] for entry in json.loads(body)["files"]}
        self.assertNotIn("uploader.env", paths)
        self.assertFalse(any(path.startswith(".env") for path in paths))
        self.assertFalse(any("/target/" in f"/{path}/" for path in paths))
        self.assertFalse(any("/dist/" in f"/{path}/" for path in paths))

    def test_file_preview_rejects_secrets_traversal_and_external_symlinks(self):
        for path in ("uploader.env", "../../etc/passwd"):
            status, _ = request(
                "/api/file?path=" + urllib.parse.quote(path, safe="")
            )
            self.assertEqual(status, 404, path)

        with tempfile.TemporaryDirectory(prefix=".flowcode-dashboard-", dir=ROOT) as temp:
            link = pathlib.Path(temp) / "outside"
            link.symlink_to("/etc/passwd")
            relative = link.relative_to(ROOT).as_posix()
            status, _ = request(
                "/api/file?path=" + urllib.parse.quote(relative, safe="")
            )
            self.assertEqual(status, 404)

    def test_non_local_hosts_and_origins_are_rejected(self):
        status, _ = request("/api/info", headers={"Host": "evil.example"})
        self.assertEqual(status, 403)
        status, _ = request("/api/info", headers={"Origin": "http://evil.example"})
        self.assertEqual(status, 403)

    def test_example_can_be_checked_through_the_allowlisted_runner(self):
        payload = json.dumps(
            {"path": "examples/phase1/01-hello.flow", "mode": "check"}
        ).encode()
        status, body = request(
            "/api/run-example",
            method="POST",
            data=payload,
            headers={"Content-Type": "application/json", "Origin": BASE_URL},
        )
        self.assertEqual(status, 200)
        result = json.loads(body)
        self.assertEqual(result["exitCode"], 0, result)


if __name__ == "__main__":
    unittest.main()
