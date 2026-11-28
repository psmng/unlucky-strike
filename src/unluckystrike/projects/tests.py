from django.test import TestCase
from django.urls import reverse


class PuzzleArcadeTests(TestCase):
    def test_project_index_renders_portfolio_layout(self):
        response = self.client.get(reverse("project_index"))

        self.assertEqual(response.status_code, 200)
        self.assertTemplateUsed(response, "project_index.html")
        self.assertContains(response, "Engineering Portfolio")
        self.assertContains(response, "PDF Tools")

    def test_separate_puzzle_pages_are_available(self):
        pages = (
            ("puzzle_arcade", "puzzle-arcade.html"),
            ("game_2048", "game-2048.html"),
            ("game_minesweeper", "game-minesweeper.html"),
            ("game_memory", "game-memory.html"),
            ("game_solitaire", "game-solitaire.html"),
            ("image_compressor", "image-compressor.html"),
            ("pdf_tools", "pdf-tools.html"),
            ("hwp_converter", "hwp-converter.html"),
        )
        for route_name, template_name in pages:
            with self.subTest(route_name=route_name):
                response = self.client.get(reverse(route_name))
                self.assertEqual(response.status_code, 200)
                self.assertTemplateUsed(response, template_name)

