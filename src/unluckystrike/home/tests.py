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


class SiteStructureTests(TestCase):
    def test_tools_hub_and_category_pages_list_every_tool(self):
        from main import catalog

        hub = self.client.get(reverse("tools_index"))
        self.assertEqual(hub.status_code, 200)
        for category in catalog.CATEGORIES:
            with self.subTest(category=category.slug):
                page = self.client.get(category.url)
                self.assertEqual(page.status_code, 200)
                self.assertContains(page, "<h1>")
                for tool in category.tools:
                    self.assertContains(hub, f'href="{tool.url}"')
                    self.assertContains(page, f'href="{tool.url}"')

    def test_catalog_links_resolve(self):
        from main import catalog

        for tool in catalog.all_tools() + list(catalog.PROJECTS):
            if tool.url_name == "system_monitoring":
                continue  # reads host CPU/disk stats; covered on the Pi, not in CI
            with self.subTest(tool=tool.title):
                self.assertEqual(self.client.get(tool.url).status_code, 200)

    def test_unknown_tool_category_is_404(self):
        self.assertEqual(self.client.get("/tools/nope/").status_code, 404)

    def test_tool_page_has_breadcrumb_h1_and_related_tools(self):
        response = self.client.get(reverse("loan_calculator"))
        self.assertContains(response, '"@type": "BreadcrumbList"')
        self.assertContains(response, 'href="/tools/calculators/"')
        self.assertContains(response, "<h1")
        self.assertContains(response, "관련 도구")
        self.assertContains(response, f'href="{reverse("date_calculator")}"')

    def test_global_nav_and_search_form_on_every_page(self):
        response = self.client.get(reverse("home_about"))
        self.assertContains(response, 'action="/search/"')
        self.assertContains(response, 'href="/tools/documents/"')
        self.assertContains(response, "images/logo.svg")

    def test_site_search_finds_tools_and_is_noindex(self):
        response = self.client.get(reverse("site_search"), {"q": "대출"})
        self.assertEqual(response.status_code, 200)
        self.assertContains(response, f'href="{reverse("loan_calculator")}"')
        self.assertContains(response, 'content="noindex, follow"')

    def test_empty_search_renders(self):
        self.assertEqual(self.client.get(reverse("site_search")).status_code, 200)

    def test_sitemap_includes_tool_hub_and_categories(self):
        body = self.client.get("/sitemap.xml").content.decode()
        self.assertIn("/tools/</loc>", body)
        self.assertIn("/tools/calculators/</loc>", body)

    def test_existing_tool_urls_are_unchanged(self):
        for path in (
            "/projects/date-calculator/", "/projects/pdf-tools/", "/projects/finance/",
            "/projects/puzzle-arcade/2048/", "/projects/object-detection",
        ):
            with self.subTest(path=path):
                self.assertEqual(self.client.get(path).status_code, 200)
