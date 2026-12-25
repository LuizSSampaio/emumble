"""Core registration and compliant-fixture self-checks (2 tests)."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

_E2E_DIR = Path(__file__).resolve().parent.parent
if str(_E2E_DIR) not in sys.path:
    sys.path.insert(0, str(_E2E_DIR))

from checks import ALL_TIERS, get_check_map, get_registered_ids  # noqa: E402
from checks.self_check_helpers import FixtureTestCase  # noqa: E402


class CoreSelfChecksTestSuite(FixtureTestCase):
    def test_00_exact_49_checks_registered(self) -> None:
        ids = get_registered_ids()
        self.assertEqual(len(ids), 49)
        self.assertEqual(len(set(ids)), 49)
        self.assertEqual(len(ALL_TIERS[1].CHECKS), 23)
        self.assertEqual(len(ALL_TIERS[2].CHECKS), 22)
        self.assertEqual(len(ALL_TIERS[3].CHECKS), 3)
        self.assertEqual(len(ALL_TIERS[4].CHECKS), 1)

    def test_01_all_49_checks_pass_on_compliant_fixture(self) -> None:
        ctx = self._ctx()
        check_map = get_check_map()
        for cid, (_, fn) in check_map.items():
            with self.subTest(check_id=cid):
                res = fn(ctx)
                self.assertEqual(
                    res.status,
                    "PASS",
                    f"{cid} failed on compliant fixture: {res.summary}\n{res.details}",
                )


if __name__ == "__main__":
    unittest.main()
