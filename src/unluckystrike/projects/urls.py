from django.urls import path
from . import views

urlpatterns = [
    path('', views.project_index, name="project_index"),
    path('puzzle-arcade/', views.puzzle_arcade_view, name='puzzle_arcade'),
    path('<project>', views.project_detail, name="project_detail"),
    path('etf/', views.etf_view, name='etf'),
    path('etf/<str:ticker>/', views.etf_detail_view, name='etf_detail'),
    path('system-monitoring/', views.system_monitoring_view, name='system_monitoring'),
    path('api/system-monitoring/', views.SystemMonitoringAPIView.as_view(), name='system_monitoring_api'),
]