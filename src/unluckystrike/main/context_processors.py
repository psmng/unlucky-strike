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
