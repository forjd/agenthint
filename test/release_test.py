import io
import sys
import unittest
from unittest.mock import call, patch
from urllib.error import HTTPError

from scripts.release_check import main, published


class ReleaseTest(unittest.TestCase):
    @unittest.skipIf(sys.version_info < (3, 11), "release script requires tomllib")
    @patch("sys.stderr", new_callable=io.StringIO)
    @patch("sys.stdout", new_callable=io.StringIO)
    @patch("scripts.release_check.published", side_effect=[True, False, True])
    def test_manifest_decisions_for_workflow(self, check, stdout, stderr):
        manifests = {
            "package.json": '{"name":"node-package","version":"1.2.3"}',
            "pyproject.toml": '[project]\nname="py-package"\nversion="2.3.4"',
            "crates/agenthint/Cargo.toml": '[package]\nname="rust-package"\nversion="3.4.5"',
        }
        with patch("pathlib.Path.read_text", lambda path, encoding: manifests[path.as_posix()]):
            main()
        self.assertEqual(stdout.getvalue(), "npm=skip\npypi=publish\ncrate=skip\n")
        self.assertEqual(check.call_args_list, [
            call("npm", "node-package", "1.2.3"),
            call("pypi", "py-package", "2.3.4"),
            call("crate", "rust-package", "3.4.5"),
        ])
        self.assertIn("already published", stderr.getvalue())

    @patch("scripts.release_check.urlopen")
    def test_queries_exact_versions(self, fetch):
        for registry, url, body in [
            ("npm", "https://registry.npmjs.org/agenthint/0.1.0", b'{"version":"0.1.0"}'),
            ("pypi", "https://pypi.org/pypi/agenthint/0.1.0/json", b'{"info":{"version":"0.1.0"}}'),
            ("crate", "https://crates.io/api/v1/crates/agenthint/0.1.0", b'{"version":{"num":"0.1.0"}}'),
        ]:
            with self.subTest(registry):
                fetch.return_value = io.BytesIO(body)
                self.assertTrue(published(registry, "agenthint", "0.1.0"))
                self.assertEqual(fetch.call_args.args[0].full_url, url)

    @patch("scripts.release_check.urlopen")
    def test_only_404_means_unpublished(self, fetch):
        fetch.side_effect = HTTPError("", 404, "missing", {}, None)
        self.assertFalse(published("npm", "agenthint", "0.1.0"))
        fetch.side_effect = HTTPError("", 503, "unavailable", {}, None)
        with self.assertRaises(HTTPError):
            published("npm", "agenthint", "0.1.0")

    @patch("scripts.release_check.urlopen")
    def test_wrong_version_stops_release(self, fetch):
        fetch.return_value = io.BytesIO(b'{"version":"0.2.0"}')
        with self.assertRaises(ValueError):
            published("npm", "agenthint", "0.1.0")
