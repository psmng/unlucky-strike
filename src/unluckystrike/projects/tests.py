from django.test import TestCase
from django.urls import reverse


class PuzzleArcadeTests(TestCase):
    def test_separate_puzzle_pages_are_available(self):
        pages = (
            ("puzzle_arcade", "puzzle-arcade.html"),
            ("game_2048", "game-2048.html"),
            ("game_minesweeper", "game-minesweeper.html"),
            ("game_memory", "game-memory.html"),
            ("game_solitaire", "game-solitaire.html"),
            ("image_compressor", "image-compressor.html"),
        )
        for route_name, template_name in pages:
            with self.subTest(route_name=route_name):
                response = self.client.get(reverse(route_name))
                self.assertEqual(response.status_code, 200)
                self.assertTemplateUsed(response, template_name)

