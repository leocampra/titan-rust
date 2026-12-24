from django.urls import path

from . import views

urlpatterns = [
    path("api/produtos", views.lista),
    path("api/pedidos", views.pede),
    path("produtos", views.vitrine),
]
