#!/usr/bin/env python3
"""Gera crates/titan-contas/dados/senhas-comuns.bin, do `senha.comum` (T187).

A entrada é uma lista de senhas, uma por linha, da mais usada para a menos. A
que está no repositório saiu de `xato-net-10-million-passwords-1000000.txt`,
do SecLists (licença MIT):

    https://github.com/danielmiessler/SecLists/tree/master/Passwords/Common-Credentials

    scripts/senhas-comuns.py lista.txt

Só entram as de 12 caracteres ou mais: as menores a regra de tamanho do
módulo de contas já recusa. De cada uma, em minúsculas, o arquivo leva os 5
primeiros bytes do SHA-256, em ordem: 46 mil senhas em 225 KB, sem nenhuma em
texto, e uma senha qualquer tem 1 chance em 24 milhões de parecer uma delas.
"""
import hashlib
import pathlib
import sys

MINIMO = 12

if len(sys.argv) != 2:
    sys.exit(__doc__)
linhas = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8", errors="strict").splitlines()
senhas = {s.lower() for s in linhas if len(s) >= MINIMO}
pedacos = sorted({hashlib.sha256(s.encode()).digest()[:5] for s in senhas})
destino = pathlib.Path(__file__).resolve().parent.parent / "crates/titan-contas/dados/senhas-comuns.bin"
destino.write_bytes(b"".join(pedacos))
print(f"{destino}: {len(pedacos)} senhas, {destino.stat().st_size} bytes")
