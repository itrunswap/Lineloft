import unittest

import audit_capabilities as audit


class CapabilityAuditTests(unittest.TestCase):
    def test_optional_packages_cannot_leak_through_indirect_dependencies(self):
        packages, features = audit.parse_tree(
            "lineloft v1.0.0 (repo)|\nproduct_config v0.1.0 (repo)|default\n"
            "audio v0.1.0 (repo)|default\nlibwebrtc v0.3.26 (git)|default (*)\n"
        )
        self.assertEqual(audit.violations(packages, features, set()), [
            "libwebrtc is present without collaboration",
            "audio is present without ai or collaboration",
        ])
        self.assertEqual(audit.violations({"audio"}, {"ai"}, {"ai"}), [])

    def test_runtime_capabilities_cannot_be_enabled_by_dependency_feature_unification(self):
        for feature in ("ai", "collaboration"):
            with self.subTest(feature=feature):
                self.assertEqual(audit.violations(set(), {feature}, set()), [f"product_config/{feature} does not match the requested profile"])
                self.assertEqual(audit.violations(set(), set(), {feature}), [f"product_config/{feature} does not match the requested profile"])

    def test_full_profile_and_mcp_dependency_are_explicit(self):
        self.assertTrue({"ai", "mcp"}.issubset(audit.capabilities(["mcp"])))
        self.assertIn("ai", audit.capabilities(["visual-tests"]))
        enabled = audit.capabilities(["full"])
        packages = set().union(*audit.OPTIONAL_PACKAGES.values())
        self.assertEqual(audit.violations(packages, audit.PRODUCT_FEATURES, enabled), [])


if __name__ == "__main__":
    unittest.main()
