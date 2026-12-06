import html
import json

from django import template
from django.conf import settings
from django.utils.html import strip_tags
from django.utils.safestring import mark_safe
from django.utils.text import Truncator

register = template.Library()

# Escape characters that could close the <script> element or start HTML.
_JSON_ESCAPES = {ord('<'): '\\u003C', ord('>'): '\\u003E', ord('&'): '\\u0026'}


def _render(data):
    payload = json.dumps(data, ensure_ascii=False).translate(_JSON_ESCAPES)
    return mark_safe('<script type="application/ld+json">' + payload + '</script>')


def _canonical(context):
    return context.get('canonical_url') or settings.SITE_URL + '/'


@register.simple_tag(takes_context=True)
def webapp_jsonld(context, name, description, category='UtilitiesApplication'):
    """WebApplication structured data for a free tool or game page."""
    return _render({
        '@context': 'https://schema.org',
        '@type': 'WebApplication',
        'name': name,
        'description': description,
        'url': _canonical(context),
        'applicationCategory': category,
        'operatingSystem': 'Any',
        'browserRequirements': 'Requires JavaScript',
        'inLanguage': 'ko',
        'isAccessibleForFree': True,
        'offers': {'@type': 'Offer', 'price': '0', 'priceCurrency': 'KRW'},
    })


@register.simple_tag(takes_context=True)
def website_jsonld(context):
    """WebSite structured data for the home page (site name in search results)."""
    return _render({
        '@context': 'https://schema.org',
        '@type': 'WebSite',
        'name': 'Unlucky Strike',
        'alternateName': ['언럭키 스트라이크', 'unluckystrike.com'],
        'url': settings.SITE_URL + '/',
        'inLanguage': 'ko',
    })


@register.simple_tag(takes_context=True)
def blogposting_jsonld(context, post):
    """BlogPosting structured data for a blog post."""
    author = post.author.get_full_name() or post.author.get_username()
    return _render({
        '@context': 'https://schema.org',
        '@type': 'BlogPosting',
        'headline': Truncator(post.title).chars(110),
        'description': post_description(post),
        'url': _canonical(context),
        'mainEntityOfPage': _canonical(context),
        'datePublished': post.created_on.isoformat(),
        'dateModified': post.last_modified.isoformat(),
        'author': {'@type': 'Person', 'name': author},
        'publisher': {'@type': 'Organization', 'name': 'Unlucky Strike', 'url': settings.SITE_URL + '/'},
        'inLanguage': 'ko',
    })


@register.filter
def post_description(post):
    """Plain-text summary of a post body for meta description (about 150 chars)."""
    text = ' '.join(html.unescape(strip_tags(post.body or '')).split())
    return Truncator(text).chars(150) or post.title


@register.simple_tag
def breadcrumb_jsonld(category, tool=None):
    """BreadcrumbList structured data: 홈 > 카테고리 (> 도구)."""
    site = settings.SITE_URL
    items = [('홈', site + '/'), (category.title, site + category.url)]
    if tool is not None:
        items.append((tool.title, site + tool.url))
    return _render({
        '@context': 'https://schema.org',
        '@type': 'BreadcrumbList',
        'itemListElement': [
            {'@type': 'ListItem', 'position': index, 'name': name, 'item': url}
            for index, (name, url) in enumerate(items, start=1)
        ],
    })
