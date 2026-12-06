from django.db.models import Q
from django.shortcuts import render
from django.utils import timezone

from blog.models import Post
from gallery.models import Gallery
from main import catalog
from projects.macro_config import MACRO_METRICS
from projects.models import IPOEvent, MacroObservation


def home_index(request):
    today = timezone.localdate()
    context = {
        'popular_tools': catalog.popular_tools(),
        'new_tools': catalog.new_tools(),
        'latest_posts': (
            Post.objects.filter(status=1)
            .order_by('-created_on')
            .prefetch_related('categories')[:8]
        ),
        'latest_galleries': Gallery.objects.order_by('-created_at')[:4],
        'macro_metrics': [
            {**metric, 'observation': MacroObservation.objects.filter(metric=metric['code']).first()}
            for metric in MACRO_METRICS
        ],
        'upcoming_ipos': IPOEvent.objects.filter(subscription_end__gte=today).order_by('subscription_start')[:4],
    }
    return render(request, 'home_index.html', context)


def home_about(request):
    return render(request, 'about.html')


def home_contact(request):
    return render(request, 'contact.html')


def home_privacy(request):
    return render(request, 'privacy.html')


def site_search(request):
    query = ' '.join(request.GET.get('q', '').split())[:100]
    tools = catalog.search_tools(query) if query else []
    posts = []
    if len(query) > 1:
        posts = (
            Post.objects.filter(status=1)
            .filter(Q(title__icontains=query) | Q(body__icontains=query))
            .order_by('-created_on')
            .prefetch_related('categories')[:20]
        )
    return render(request, 'site_search.html', {
        'search_query': query,
        'tool_results': tools,
        'post_results': posts,
    })
