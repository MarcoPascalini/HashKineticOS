# Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
import unittest
import interoperability as suite

class Safety(unittest.TestCase):
    def test_geometry_refuses_overlap_and_out_of_bounds(self):
        for parts in [[{'start': 2, 'size': 8}, {'start': 4, 'size': 2}], [{'start': 9, 'size': 2}]]:
            with self.assertRaises(ValueError):
                suite.ntfs_range({'partitiontable': {'unit': 'sectors', 'partitions': parts}}, 5120)

    def test_manifest_refuses_contradictory_deleted_file(self):
        with self.assertRaises(ValueError):
            suite.validate_manifest({'creator': 'Windows', 'writer': 'HKOS-native', 'files': {'/a': '0'*64}, 'absent': ['/a']})

    def test_creator_does_not_imply_native_writer(self):
        with self.assertRaises(ValueError):
            suite.validate_manifest({'creator': 'HKOS', 'files': {'/a': '0'*64}})

    def test_foreign_creator_and_host_writer_are_explicitly_supported(self):
        suite.validate_manifest({'creator': 'Windows', 'writer': 'HKOS-host-experimental', 'files': {'/a': 'a'*64}, 'absent': ['/b']})
        self.assertEqual(suite.ntfs_range({'partitiontable': {'unit': 'sectors', 'partitions': [{'start': 1, 'size': 2}]}}, 1536), [(1, 3)])

if __name__ == '__main__': unittest.main()