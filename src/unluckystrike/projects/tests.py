from django.test import TestCase
from django.urls import reverse


class PuzzleArcadeTests(TestCase):
    def test_puzzle_arcade_page_is_available(self):
        response = self.client.get(reverse("puzzle_arcade"))

        self.assertEqual(response.status_code, 200)
        self.assertTemplateUsed(response, "puzzle-arcade.html")
        self.assertContains(response, "Puzzle Arcade")

