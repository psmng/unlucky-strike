from django.contrib import admin
from .models import (
    Currency,
    Dividend,
    ETF,
    MacroAlertDelivery,
    MacroAlertRule,
    MacroObservation,
)

admin.site.register(ETF)
admin.site.register(Dividend)
admin.site.register(Currency)


@admin.register(MacroObservation)
class MacroObservationAdmin(admin.ModelAdmin):
    list_display = ("metric", "observed_on", "value", "fetched_at")
    list_filter = ("metric",)
    readonly_fields = ("metric", "observed_on", "value", "fetched_at")

    def has_add_permission(self, request):
        return False

    def has_change_permission(self, request, obj=None):
        return False


@admin.register(MacroAlertRule)
class MacroAlertRuleAdmin(admin.ModelAdmin):
    list_display = ("metric", "operator", "threshold", "is_active", "created_at")
    list_filter = ("metric", "operator", "is_active")
    list_editable = ("is_active",)


@admin.register(MacroAlertDelivery)
class MacroAlertDeliveryAdmin(admin.ModelAdmin):
    list_display = ("rule", "observation", "delivered_at")
    readonly_fields = ("rule", "observation", "delivered_at")

    def has_add_permission(self, request):
        return False

    def has_change_permission(self, request, obj=None):
        return False
