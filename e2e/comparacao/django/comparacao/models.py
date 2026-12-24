from django.db import models


class Produto(models.Model):
    nome = models.CharField(max_length=80)
    categoria = models.CharField(max_length=40, db_index=True)
    preco = models.DecimalField(max_digits=28, decimal_places=2)
    estoque = models.BigIntegerField()

    class Meta:
        db_table = "produto"
        managed = False


class Pedido(models.Model):
    cliente = models.CharField(max_length=60)
    produto_id = models.BigIntegerField()
    quantidade = models.BigIntegerField()
    total = models.DecimalField(max_digits=28, decimal_places=2)

    class Meta:
        db_table = "pedido"
        managed = False
