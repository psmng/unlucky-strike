from django.test import TestCase, override_settings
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


class SeoMetaTests(TestCase):
    @override_settings(ALLOWED_HOSTS=["www.unluckystrike.com"])
    def test_pages_are_korean_with_absolute_canonical_and_og_url(self):
        url = reverse("date_calculator")
        html = self.client.get(url + "?utm_source=x", HTTP_HOST="www.unluckystrike.com").content.decode()

        self.assertIn('<html lang="ko">', html)
        self.assertIn(f'<link rel="canonical" href="https://unluckystrike.com{url}">', html)
        self.assertIn(f'<meta property="og:url" content="https://unluckystrike.com{url}">', html)
        self.assertIn('content="https://unluckystrike.com/static/images/unluckystrike_logo_og.png"', html)

    def test_canonical_keeps_pagination_only(self):
        about = reverse("home_about")
        response = self.client.get(about + "?page=2&sort=x")
        self.assertContains(response, f'rel="canonical" href="https://unluckystrike.com{about}?page=2"')

    def test_legacy_universal_analytics_removed(self):
        html = self.client.get(reverse("home_index")).content.decode()

        self.assertNotIn("UA-122725080-3", html)
        self.assertIn("GTM-P82J5MW4", html)
        self.assertEqual(html.count("gtag('config', 'G-Q1ZMP076V4')"), 1)

    def test_home_has_website_jsonld_and_links_to_tools(self):
        response = self.client.get(reverse("home_index"))

        self.assertContains(response, '"@type": "WebSite"')
        for name in ("date_calculator", "image_compressor", "pdf_tools", "puzzle_arcade"):
            self.assertContains(response, f'href="{reverse(name)}"')

    def test_tool_pages_have_description_and_webapplication_jsonld(self):
        for name in (
            "date_calculator", "character_counter", "image_compressor", "pdf_tools",
            "hwp_converter", "regex_tester", "game_2048", "puzzle_arcade",
        ):
            with self.subTest(name=name):
                response = self.client.get(reverse(name))
                self.assertContains(response, '<meta name="description"')
                self.assertContains(response, '"@type": "WebApplication"')
                self.assertContains(response, '"price": "0"')
