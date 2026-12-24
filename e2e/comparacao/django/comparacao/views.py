import json

from django import forms
from django.db import transaction
from django.http import JsonResponse
from django.shortcuts import get_object_or_404, render
from django.views.decorators.csrf import csrf_exempt
from django.views.decorators.http import require_GET, require_POST

from .models import Pedido, Produto


class NovoPedido(forms.Form):
    cliente = forms.CharField(min_length=1, max_length=60)
    produto_id = forms.IntegerField()
    quantidade = forms.IntegerField(min_value=1, max_value=100)


@require_GET
def lista(request):
    achados = Produto.objects.filter(categoria=request.GET.get("c", ""))
    itens = achados.order_by("id").values("id", "nome", "categoria", "preco", "estoque")[:20]
    return JsonResponse({"itens": list(itens), "total": achados.count()})


@csrf_exempt
@require_POST
def pede(request):
    novo = NovoPedido(json.loads(request.body))
    if not novo.is_valid():
        return JsonResponse({"erros": novo.errors}, status=422)
    dados = novo.cleaned_data
    with transaction.atomic():
        produto = get_object_or_404(Produto, pk=dados["produto_id"])
        feito = Pedido.objects.create(**dados, total=produto.preco * dados["quantidade"])
    return JsonResponse({"id": feito.pk, "total": feito.total})


@require_GET
def vitrine(request):
    categoria = request.GET.get("c", "")
    produtos = Produto.objects.filter(categoria=categoria).order_by("id")[:50]
    return render(request, "vitrine.html", {"categoria": categoria, "produtos": produtos})
