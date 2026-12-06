from django.contrib.auth.models import User
from django.test import TestCase

from .models import Post


class BlogSeoTests(TestCase):
    def test_post_detail_has_text_description_and_blogposting_jsonld(self):
        author = User.objects.create_user("writer", password="x")
        post = Post.objects.create(
            title="첫 글",
            slug="first-post",
            author=author,
            body="<p>본문 &amp; 요약 <script>alert(1)</script></p>",
        )

        response = self.client.get(post.get_absolute_url())

        self.assertEqual(response.status_code, 200)
        self.assertContains(response, '<meta name="description" content="본문 &amp; 요약 alert(1)">')
        self.assertContains(response, '<meta property="og:type" content="article">')
        self.assertContains(response, '"@type": "BlogPosting"')
        self.assertContains(response, '"headline": "첫 글"')
        self.assertNotContains(response, "<script>alert(1)</script>\"")
