from django.urls import path
from . import views

urlpatterns = [
    path('', views.project_index, name="project_index"),
    path('finance/', views.finance_dashboard_view, name='finance_dashboard'),
    path('puzzle-arcade/', views.puzzle_arcade_view, name='puzzle_arcade'),
    path('gathering-tools/', views.gathering_tools_view, name='gathering_tools'),
    path('puzzle-arcade/2048/', views.game_2048_view, name='game_2048'),
    path('puzzle-arcade/minesweeper/', views.game_minesweeper_view, name='game_minesweeper'),
    path('puzzle-arcade/memory/', views.game_memory_view, name='game_memory'),
    path('puzzle-arcade/solitaire/', views.game_solitaire_view, name='game_solitaire'),
    path('image-compressor/', views.image_compressor_view, name='image_compressor'),
    path('pdf-tools/', views.pdf_tools_view, name='pdf_tools'),
    path('hwp-converter/', views.hwp_converter_view, name='hwp_converter'),
    path('character-counter/', views.character_counter_view, name='character_counter'),
    path('regex-tester/', views.regex_tester_view, name='regex_tester'),
    path('date-calculator/', views.date_calculator_view, name='date_calculator'),
    path('unit-converter/', views.unit_converter_view, name='unit_converter'),
    path('percentage-calculator/', views.percentage_calculator_view, name='percentage_calculator'),
    path('loan-calculator/', views.loan_calculator_view, name='loan_calculator'),
    path('bmi-calculator/', views.bmi_calculator_view, name='bmi_calculator'),
    path('<project>', views.project_detail, name="project_detail"),
    path('etf/', views.etf_view, name='etf'),
    path('etf/<str:ticker>/', views.etf_detail_view, name='etf_detail'),
    path('system-monitoring/', views.system_monitoring_view, name='system_monitoring'),
    path('api/system-monitoring/', views.SystemMonitoringAPIView.as_view(), name='system_monitoring_api'),
]