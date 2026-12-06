from django.test import TestCase
from django.urls import reverse


class SiteBasicsTests(TestCase):
    def test_privacy_page_renders(self):
        response = self.client.get(reverse("home_privacy"))

        self.assertEqual(response.status_code, 200)
        self.assertContains(response, "개인정보처리방침")
        self.assertContains(response, "Google AdSense")

    def test_footer_links_to_privacy_page(self):
        response = self.client.get(reverse("home_about"))

        self.assertContains(response, f'href="{reverse("home_privacy")}"')

    def test_sitemap_includes_privacy_page(self):
        response = self.client.get("/sitemap.xml")

        self.assertContains(response, reverse("home_privacy"))

    def test_robots_allows_all_crawlers_but_blocks_admin(self):
        response = self.client.get("/robots.txt")
        body = response.content.decode()

        self.assertEqual(response.status_code, 200)
        self.assertIn("User-agent: *\nAllow: /", body)
        self.assertNotIn("Disallow: /\n", body)
        self.assertIn("Disallow: /admin/", body)
        self.assertIn("Sitemap: https://unluckystrike.com/sitemap.xml", body)

    def test_ad_unit_is_in_body_not_head(self):
        html = self.client.get(reverse("home_about")).content.decode()
        head, body = html.split("</head>", 1)

        self.assertNotIn('class="adsbygoogle"', head)
        self.assertIn('class="adsbygoogle"', body)
