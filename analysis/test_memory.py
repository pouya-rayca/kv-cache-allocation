import unittest

from analysis.memory import Layout


class MemoryTests(unittest.TestCase):
    def test_grouped_query(self):
        plan = Layout(32, 8, 128, 16, 16).estimate(2**30, 0)
        self.assertEqual(plan["physical_page_bytes"], 2**21)
        self.assertEqual(plan["pages"], 512)
        self.assertEqual(plan["stranded_bytes"], 0)

    def test_separate_alignment(self):
        layout = Layout(2, 1, 1, 4, 1, alignment_bytes=32, page_metadata_bytes=1)
        plan = layout.estimate(400, 60)
        self.assertEqual(plan["physical_page_bytes"], 160)
        self.assertEqual(plan["pages"], 2)
        self.assertEqual(plan["stranded_bytes"], 20)

    def test_no_room(self):
        with self.assertRaises(ValueError):
            Layout(32, 8, 128, 16, 16).estimate(100, 50)
