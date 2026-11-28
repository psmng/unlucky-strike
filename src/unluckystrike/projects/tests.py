from django.test import TestCase
from django.urls import reverse
from main.sitemaps import ProjectViewSitemap


class PuzzleArcadeTests(TestCase):
    def test_project_sitemap_includes_named_project_pages_automatically(self):
        names = set(ProjectViewSitemap().items())

        self.assertIn("hwp_converter", names)
        self.assertIn("pdf_tools", names)
        self.assertIn("puzzle_arcade", names)
        self.assertNotIn("project_detail", names)
        self.assertNotIn("system_monitoring_api", names)
        self.assertIn("/projects/hwp-converter/", ProjectViewSitemap().location("hwp_converter"))

    def test_project_index_renders_portfolio_layout(self):
        response = self.client.get(reverse("project_index"))

        self.assertEqual(response.status_code, 200)
        self.assertTemplateUsed(response, "project_index.html")
        self.assertContains(response, "Projects")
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
            ("character_counter", "character-counter.html"),
            ("regex_tester", "regex-tester.html"),
        )
        for route_name, template_name in pages:
            with self.subTest(route_name=route_name):
                response = self.client.get(reverse(route_name))
                self.assertEqual(response.status_code, 200)
                self.assertTemplateUsed(response, template_name)

