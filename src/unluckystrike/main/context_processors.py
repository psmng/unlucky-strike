from django.conf import settings
from blog.models import Category


def blog_categories(request):
    """
    Returns all blog categories to be available in all templates.
    """
    return {
        'blog_categories': Category.objects.all()
    }

def seo(request):
    """
    Canonical URL and site origin for meta tags and structured data.

    Built from settings.SITE_URL instead of the request host so that
    www/non-www and http/https variants all point to one URL.
    """
    site_url = settings.SITE_URL
    canonical_url = site_url + request.path
    page = request.GET.get('page', '')
    if page.isdigit() and int(page) > 1:
        canonical_url += '?page=' + page
    return {
        'site_url': site_url,
        'canonical_url': canonical_url,
    }


def site_nav(request):
    """
    Navigation data for base.html: tool categories for the menu and footer,
    and, on tool pages, the current tool for breadcrumbs and related links.
    """
    from main import catalog

    match = getattr(request, 'resolver_match', None)
    tool = category = None
    if match is not None and match.url_name:
        args = tuple(match.args) or tuple(
            value for value in match.kwargs.values() if isinstance(value, str)
        )
        tool, category = catalog.find_tool(match.url_name, args)
    if category is None and match is not None and match.url_name == 'tools_category':
        category = catalog.CATEGORY_BY_SLUG.get(match.kwargs.get('category'))
    return {
        'tool_categories': catalog.CATEGORIES,
        'current_tool': tool,
        'current_category': category,
        'related_tools': catalog.related_tools(tool, category) if tool else [],
    }
