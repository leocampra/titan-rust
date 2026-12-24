# Oráculo do selfhost Rust × Node

O `selfhost/` é o compilador do Titan escrito em Titan. Ele usa records,
enums recursivos, maps, `texto` e `io`, então é o maior programa Titan que
existe. Este oráculo o compila com `titanc --alvo ambos --node` e roda o
`titanself` nos dois alvos sobre centenas de programas mutados (por padrão,
360 mutantes em três modos). Confere stdout, stderr e código de saída.

    cargo build -p titanc
    python3 crates/titan-cliente/oraculo/selfhost/oraculo.py --semente 2

Os arquivos sem mutação ficam no teste de integração
`t124_o_selfhost_roda_no_node_com_a_mesma_saida`. Os mutantes cobrem os
caminhos de erro, e o oráculo leva alguns minutos, por isso fica fora da
regressão. Rode de novo ao mexer no backend JS (`titanc/src/js/`) ou no
runtime (`crates/titan-cliente/js/`).
