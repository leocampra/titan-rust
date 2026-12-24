# Como o tutorial do FastAPI: SQLModel, uma sessão por requisição e funções
# `def`, que rodam no conjunto de threads.
import os
from decimal import Decimal
from typing import Annotated

from fastapi import Depends, FastAPI, HTTPException, Request
from fastapi.templating import Jinja2Templates
from sqlmodel import Field, Session, SQLModel, create_engine, func, select

engine = create_engine(f"postgresql+psycopg://postgres:comparacao@{os.environ['BANCO']}/comparacao")
modelos = Jinja2Templates(directory="templates")
app = FastAPI()


class Produto(SQLModel, table=True):
    id: int | None = Field(default=None, primary_key=True)
    nome: str = Field(max_length=80)
    categoria: str = Field(max_length=40, index=True)
    preco: Decimal = Field(max_digits=28, decimal_places=2)
    estoque: int


class Pedido(SQLModel, table=True):
    id: int | None = Field(default=None, primary_key=True)
    cliente: str = Field(max_length=60)
    produto_id: int
    quantidade: int
    total: Decimal = Field(max_digits=28, decimal_places=2)


class Lista(SQLModel):
    itens: list[Produto]
    total: int


class NovoPedido(SQLModel):
    cliente: str = Field(min_length=1, max_length=60)
    produto_id: int
    quantidade: int = Field(ge=1, le=100)


class Feito(SQLModel):
    id: int
    total: Decimal


def sessao():
    with Session(engine) as s:
        yield s


Sessao = Annotated[Session, Depends(sessao)]


def da_categoria(s: Session, c: str, quantos: int):
    return s.exec(select(Produto).where(Produto.categoria == c).order_by(Produto.id).limit(quantos)).all()


@app.get("/api/produtos")
def lista(s: Sessao, c: str) -> Lista:
    total = s.exec(select(func.count()).select_from(Produto).where(Produto.categoria == c)).one()
    return Lista(itens=da_categoria(s, c, 20), total=total)


@app.post("/api/pedidos")
def pede(s: Sessao, novo: NovoPedido) -> Feito:
    produto = s.get(Produto, novo.produto_id)
    if produto is None:
        raise HTTPException(404)
    feito = Pedido(**novo.model_dump(), total=produto.preco * novo.quantidade)
    s.add(feito)
    s.commit()
    s.refresh(feito)
    return Feito(id=feito.id, total=feito.total)


@app.get("/produtos")
def vitrine(request: Request, s: Sessao, c: str):
    return modelos.TemplateResponse(request, "vitrine.html", {"categoria": c, "produtos": da_categoria(s, c, 50)})
