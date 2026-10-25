"""Regression for proving geometric regeneration independently of allocated IDs."""
import unittest
from verify_extended_profiles import assert_position_change


class RegenerationGeometryTests(unittest.TestCase):
    def test_id_only_renumbering_is_not_a_geometry_change(self):
        before={'vertices':{'1':[0.,0.,0.],'2':[1.,0.,0.]}}
        after={'vertices':{'18446744073709551614':[1.,0.,0.],
                           '9007199254740995':[0.,0.,0.]}}
        with self.assertRaisesRegex(AssertionError,'ID-independent positions'):
            assert_position_change(before,after)

    def test_actual_coordinate_change_is_detected(self):
        before={'vertices':{'1':[0.,0.,0.],'2':[1.,0.,0.]}}
        after={'vertices':{'1':[0.,0.,.125],'2':[1.,0.,0.]}}
        assert_position_change(before,after)


if __name__=='__main__':unittest.main()
