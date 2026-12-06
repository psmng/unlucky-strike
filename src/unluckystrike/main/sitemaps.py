#-*- coding: utf-8 -*-

from django.contrib.sitemaps import Sitemap
from django.urls import URLPattern, reverse
from blog.models import Post, Category
from projects import urls as project_urls
from main import catalog


class StaticViewSitemap(Sitemap):
    priority = 0.5
    changefreq = 'daily'

    def items(self):
        return [
            'home_index',
            'home_about',
            'home_contact',
            'home_privacy',
            'project_index',
            'tools_index',
            'blog_index',
            'gallery:gallery_index',
        ]

    def location(self, item):
        return reverse(item)


class ProjectViewSitemap(Sitemap):
    priority = 0.7
    changefreq = 'weekly'

    def items(self):
        return [
            pattern.name
            for pattern in project_urls.urlpatterns
            if self._is_indexable_project_pattern(pattern)
        ]

    def location(self, item):
        return reverse(item)

    @staticmethod
    def _is_indexable_project_pattern(pattern):
        if not isinstance(pattern, URLPattern) or not pattern.name:
            return False

        # Dynamic routes require arguments and API routes are not pages.
        if pattern.pattern.converters:
            return False

        route = str(pattern.pattern)
        if route.startswith("api/") or route in {"<project>"}:
            return False

        return True


class PostSiteMap(Sitemap):
    priority = 0.6
    changefreq = 'weekly'

    def items(self):
        return Post.objects.all().filter(status=1).order_by('-created_on')

    def lastmod(self, obj):
        return obj.last_modified


class CategorySiteMap(Sitemap):
    priority = 0.6
    changefreq = 'weekly'

    def items(self):
        return Category.objects.all()

    def lastmod(self, obj):
        return obj.last_modified

class ToolCategorySitemap(Sitemap):
    priority = 0.6
    changefreq = 'weekly'

    def items(self):
        return list(catalog.CATEGORIES)

    def location(self, item):
        return item.url
