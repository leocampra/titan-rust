# Curso: um sistema web com o Titan

38 aulas em vídeo, uns 5h19. O aluno começa sem conhecer a linguagem e termina com um sistema no ar.

- **Para quem:** quem já programa em alguma linguagem. Não precisa conhecer Titan, Rust nem outro framework web. HTML básico ajuda.
- **O que ele constrói:** o sistema de uma assistência técnica. Site da loja, clientes, ordens de serviço, login, painel, foto do aparelho, link para o cliente acompanhar, aviso por e-mail, API, testes e a publicação.
- **Como está dividido:** o módulo 1 é só a linguagem, no terminal. Do módulo 2 em diante, o framework, sempre no mesmo projeto.

## A grade

### Módulo 1: A linguagem Titan (11 aulas, 83 min)

| Aula | Tema | Min | Ao final, o aluno |
|---:|---|---:|---|
| 01 | [O que é o Titan e o que vamos construir](aulas/aula-01-o-que-e-o-titan.md) | 6 | sabe para que serve o Titan e o que vai ter pronto no fim do curso |
| 02 | [Preparar o computador](aulas/aula-02-instalar.md) | 8 | tem o Titan instalado e o VS Code entendendo os arquivos `.titan` |
| 03 | [O primeiro programa](aulas/aula-03-ola-mundo.md) | 6 | escreve, compila e roda um programa em Titan, e sabe o que o compilador fez |
| 04 | [Variáveis, números e dinheiro](aulas/aula-04-variaveis-e-tipos.md) | 8 | declara variáveis e sabe por que dinheiro usa `decimal` |
| 05 | [Decidir e repetir](aulas/aula-05-decidir-e-repetir.md) | 8 | usa `if`, `for` e `while` |
| 06 | [Funções](aulas/aula-06-funcoes.md) | 7 | separa um cálculo numa função com nome, entrada e saída |
| 07 | [Listas e mapas](aulas/aula-07-listas-e-mapas.md) | 8 | guarda vários valores numa lista e procura por nome num mapa |
| 08 | [Records: juntar o que anda junto](aulas/aula-08-records.md) | 8 | cria um tipo próprio, com campos e métodos |
| 09 | [Quando o valor pode não existir](aulas/aula-09-opcional.md) | 7 | usa o tipo opcional e sabe por que o compilador exige o teste |
| 10 | [Uma opção entre algumas: enum e match](aulas/aula-10-enum-e-match.md) | 7 | representa situações com `enum` e trata todas com `match` |
| 11 | [Vários arquivos, regras e o primeiro teste](aulas/aula-11-projeto-e-testes.md) | 10 | monta um projeto com `titan.toml`, valida dados com regras e escreve um teste |

### Módulo 2: O primeiro site (4 aulas, 34 min)

| Aula | Tema | Min | Ao final, o aluno |
|---:|---|---:|---|
| 12 | [O projeto do site e as rotas](aulas/aula-12-primeiro-site.md) | 8 | tem um servidor no ar na própria máquina e sabe criar um endereço |
| 13 | [A primeira página de verdade: o componente](aulas/aula-13-componente.md) | 9 | cria um componente com HTML e CSS separados e mostra dados nele |
| 14 | [A moldura, os links e os arquivos públicos](aulas/aula-14-moldura.md) | 9 | tem uma moldura para todas as páginas, um menu e um logo |
| 15 | [Uma página para cada serviço](aulas/aula-15-parametros-e-404.md) | 8 | lê um valor do endereço, responde 404 quando não existe e tem a própria página de erro |

### Módulo 3: O banco de dados (4 aulas, 36 min)

| Aula | Tema | Min | Ao final, o aluno |
|---:|---|---:|---|
| 16 | [O banco de dados: modelo, migração e sementes](aulas/aula-16-modelo-e-migracao.md) | 10 | guarda clientes num banco e os mostra numa página |
| 17 | [Uma ordem pertence a um cliente](aulas/aula-17-relacoes.md) | 9 | liga duas tabelas e usa um `enum` como coluna |
| 18 | [Buscar, filtrar e contar](aulas/aula-18-consultas.md) | 9 | faz uma caixa de busca e um filtro por situação |
| 19 | [Mudar o banco sem perder os dados](aulas/aula-19-mudar-o-banco.md) | 8 | acrescenta uma coluna numa tabela com dados, confere o SQL e sabe voltar atrás |

### Módulo 4: Formulários (4 aulas, 36 min)

| Aula | Tema | Min | Ao final, o aluno |
|---:|---|---:|---|
| 20 | [O primeiro formulário](aulas/aula-20-formulario.md) | 10 | cadastra um cliente pelo navegador, com os erros aparecendo embaixo de cada campo |
| 21 | [Editar e excluir](aulas/aula-21-editar-e-excluir.md) | 9 | tem o cadastro completo, com as sete ações numa linha de rota |
| 22 | [Abrir uma ordem: lista de escolha, dinheiro e regra sua](aulas/aula-22-abrir-uma-ordem.md) | 9 | faz um formulário com `<select>`, texto longo e valor em dinheiro, e devolve um erro que só ele sabe conferir |
| 23 | [A ordem anda: a regra do negócio](aulas/aula-23-regra-de-negocio.md) | 8 | cria uma ação própria, com um botão e uma regra que o sistema não deixa furar |

### Módulo 5: Contas e segurança (4 aulas, 37 min)

| Aula | Tema | Min | Ao final, o aluno |
|---:|---|---:|---|
| 24 | [Entrar no sistema](aulas/aula-24-entrar.md) | 10 | tem cadastro, entrada, saída e troca de senha, e uma página que só abre para quem entrou |
| 25 | [Cada loja no seu canto](aulas/aula-25-dono.md) | 11 | faz com que cada conta só veja e só mude o que é dela |
| 26 | [O gerador: um cadastro inteiro em um comando](aulas/aula-26-gerador.md) | 7 | gera um cadastro com páginas, dono, banco e testes, e muda o que quiser nele |
| 27 | [Ataque o seu próprio sistema](aulas/aula-27-seguranca.md) | 9 | conhece quatro ataques comuns, viu cada um falhar e sabe o que continua sendo responsabilidade dele |

### Módulo 6: Páginas que respondem (3 aulas, 24 min)

| Aula | Tema | Min | Ao final, o aluno |
|---:|---|---:|---|
| 28 | [O painel: as contas no banco](aulas/aula-28-painel.md) | 9 | agrupa e soma no banco e mostra o resultado num painel |
| 29 | [A tela: trocar sem recarregar](aulas/aula-29-tela.md) | 8 | guarda um estado no navegador e navega entre telas sem recarregar |
| 30 | [A ilha: um pedaço vivo numa página comum](aulas/aula-30-ilha.md) | 7 | põe uma calculadora de parcelas numa página pública, sem transformar o site inteiro |

### Módulo 7: Além da página (4 aulas, 34 min)

| Aula | Tema | Min | Ao final, o aluno |
|---:|---|---:|---|
| 31 | [A foto do aparelho](aulas/aula-31-foto.md) | 9 | recebe uma imagem, guarda fora do banco e a mostra só para o dono |
| 32 | [O link do cliente](aulas/aula-32-link-do-cliente.md) | 8 | cria um endereço assinado, que abre uma única ordem, sem login e com prazo |
| 33 | ["Seu aparelho está pronto": e-mail e tarefas](aulas/aula-33-email.md) | 9 | manda um e-mail em segundo plano, sem travar a página e sem perder o envio |
| 34 | [A API: os mesmos dados para outros programas](aulas/aula-34-api.md) | 8 | oferece dados em JSON, com documentação pronta, e sabe o que não expor |

### Módulo 8: Qualidade e produção (4 aulas, 35 min)

| Aula | Tema | Min | Ao final, o aluno |
|---:|---|---:|---|
| 35 | [Testes: mexer sem medo](aulas/aula-35-testes.md) | 10 | testa uma regra, uma página e um e-mail, e vê um teste pegar uma falha de segurança |
| 36 | [Do SQLite para o Postgres](aulas/aula-36-postgres.md) | 7 | roda o mesmo sistema num Postgres e sabe quando vale a pena |
| 37 | [No ar](aulas/aula-37-no-ar.md) | 12 | gera o executável de produção e o publica num servidor, e sabe atualizar e voltar atrás |
| 38 | [O que você construiu, e o próximo sistema](aulas/aula-38-encerramento.md) | 6 | revê o que aprendeu e escolhe o próprio projeto |

## Antes de gravar

1. **Conferir tudo:** `curso/conferir.py`. Ele roda as 38 aulas como um aluno, do zero, em poucos minutos. Se o Titan mudou e uma aula deixou de funcionar, ele diz qual e onde.
2. **Fazer o pacote do aluno:** `scripts/pacote.sh` cria o `target/pacote/titan.tar.gz`, que a aula 02 instala. Ele precisa estar num endereço público antes da aula 02 ir ao ar: veja "O que falta decidir".
3. **Juntar o código das aulas:** `curso/conferir.py --entregar` cria o `target/curso/codigo-das-aulas.zip`, com o projeto ao fim de cada aula, para a descrição dos vídeos.
4. **Usar um usuário limpo do Linux ou do WSL** para gravar, com a pasta `~/curso` vazia. Assim a tela mostra o que o aluno vê, e nada seu aparece.
5. **Deixar o terminal e o editor com letra grande** (18 ou mais), em tela de 1920 × 1080, com o navegador em português.

## Como usar o roteiro

- O que está em `>` é a fala. Use as suas palavras; não precisa ler.
- **Tela:** diz o que aparece.
- Os blocos de código são o que você digita, na ordem. Num bloco com `+` e `-`, o `+` entra e o `-` sai.
- "Erro de propósito" é para mostrar errado mesmo: o aluno vai ver essa mensagem um dia.
- "Nota para você" não vai ao vídeo.
- Os comentários `<!-- ... -->` são do `conferir.py`. Eles não aparecem quando o arquivo é aberto formatado.
- O rosto aparece na abertura de cada módulo. No resto, tela e voz.

Para começar a gravar no meio do curso, o projeto pronto de cada aula está em `target/curso/aulas/NN/curso/`, depois do `conferir.py`. Para gravar a aula 20, copie o da 19.

Mudou uma aula? Rode `curso/conferir.py 20-` (da 20 em diante): cada aula parte do projeto da anterior. Para escrever uma nova, use o `modelo-aula.md`.

## O que foi conferido, e como

| O quê | Como |
|---|---|
| O código e as saídas das 38 aulas | `curso/conferir.py`, nesta máquina |
| O sistema final com o Postgres, publicado como na aula 37 | `curso/conferir-no-ar.sh`, no servidor de homologação, numa stack que é apagada no fim |
| O que depende do navegador (aulas 20, 22, 29 e 30) e a largura no celular | o mesmo `conferir-no-ar.sh`, com o Chromium; as capturas ficam em `target/curso/capturas/` |
| A instalação da aula 02 | `scripts/pacote/testar.sh`, num Ubuntu limpo, no 24.04 e no 26.04 (uns 6 minutos e 2 GB em disco) |

**Não foi conferido:** a emissão do certificado (`arquivos/traefik.yml`) num domínio de verdade, o envio por um servidor de e-mail real e a instalação num Mac.

## O que falta decidir

- **Onde o aluno baixa o Titan.** O repositório do GitHub ainda não tem o framework. Sem um endereço público para o `titan.tar.gz`, a aula 02 não pode ser publicada.
- **A extensão do VS Code** vai dentro do pacote; ela não está na loja de extensões.
- **Mac e Windows sem o WSL** ficam de fora até alguém testar.
- **O nome do curso** e a capa. "Um sistema web com o Titan" é provisório.
