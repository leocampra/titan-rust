# Aula 37 · No ar

**Módulo 8: Qualidade e produção** · 12 min (corte as esperas) · pasta `~/curso/assistencia`

**Ao final, o aluno** gera o executável de produção e o publica num servidor, e sabe atualizar e voltar atrás.

**Deixe pronto antes de gravar:**
- um servidor Linux com Docker, em modo Swarm, e um Traefik no ar (veja o quadro do fim);
- um domínio, ou um endereço de teste, apontando para ele;
- os segredos já criados num arquivo, **fora da gravação**.

## Abertura

> Chegou a hora. O que rodava na sua máquina vai para a internet, com cadeado e com o seu endereço.

## 1. O executável

```sh
titan construir
ls -lh assistencia
```
```saida
assistencia
```

> Este arquivo é o sistema inteiro. O servidor, as páginas, o CSS, o JavaScript, as migrações. É mais demorado que o `titan servir`, porque agora ele otimiza. Para rodar em outro Linux tão novo quanto o seu, basta copiar.

## 2. Os arquivos da publicação

```sh
titan gerar implantacao --banco postgres
```
```saida
criado: Dockerfile
criado: .dockerignore
criado: stack.yml
```

**Tela:** abra o `Dockerfile` e depois o `stack.yml`.

> O `Dockerfile` põe só o executável numa imagem mínima, que não tem nem terminal dentro. Menos coisa, menos porta para atacar.

> O `stack.yml` descreve o que vai rodar: duas cópias do sistema, para uma atender enquanto a outra é trocada, e o Postgres, numa rede em que só o sistema entra. O começo do arquivo lista tudo o que você precisa preencher.

## 3. No servidor

**Tela:** o terminal do servidor. Copie o executável, o `Dockerfile`, o `.dockerignore` e o `stack.yml`.

<!-- pula -->
```sh
scp assistencia Dockerfile .dockerignore stack.yml usuario@servidor:assistencia/
ssh usuario@servidor
cd assistencia
docker build -t assistencia:1 .
```

**Tela:** o arquivo dos segredos, com valores de exemplo. Os de verdade você não mostra.

<!-- pula -->
```sh
export IMAGEM=assistencia:1
export DOMINIO=assistencia.exemplo.com
export REDE_DO_TRAEFIK=traefik
export SENHA_DO_BANCO=$(openssl rand -hex 24)
export TITAN_SEGREDO=$(openssl rand -base64 48)
export TITAN_SMTP_URL='smtps://usuario:senha@smtp.exemplo.com'
export TITAN_EMAIL_DE='Assistência da Bia <oi@assistencia.exemplo.com>'
docker stack deploy -c stack.yml assistencia
```

> Guarde estes segredos. Na próxima atualização são os mesmos. Se perder a senha do banco, perde o banco.

**Tela:** o navegador, no endereço de verdade. Cadastre-se.

> Está no ar. Cadastro, foto, e-mail chegando na caixa de entrada.

> As sementes não rodam aqui: a conta de exemplo tem uma senha que está no vídeo. O primeiro usuário é você, pela página de cadastro.

## 4. Atualizar

**Tela:** mude uma frase na página inicial. Rode os testes, construa, copie e faça a imagem 2.

<!-- pula -->
```sh
docker build -t assistencia:2 .
export IMAGEM=assistencia:2
docker stack deploy -c stack.yml assistencia
```

**Tela:** atualize o site algumas vezes durante a troca.

> Não caiu. A cópia nova sobe, o sistema confere se ela responde, e só então a velha sai. Se a nova não ficar de pé, o Docker volta para a anterior sozinho.

## 5. Antes de chamar gente

**Tela:** esta lista.

- Cópia de segurança do banco, todo dia, em outra máquina. E teste a volta: cópia que nunca foi restaurada não é cópia.
- Os segredos guardados fora do servidor.
- O endereço `/_titan/pronto` num monitor, que avisa quando cair.
- Uma página de privacidade: você guarda nome, telefone e e-mail de pessoas.

## O servidor, para quem não tem um

| Passo | Comando |
|:--|:--|
| Instalar o Docker | o roteiro oficial, em docs.docker.com |
| Ligar o Swarm | `docker swarm init` |
| A rede do Traefik | `docker network create --driver overlay traefik` |
| O Traefik, com certificado | `EMAIL=voce@exemplo.com docker stack deploy -c traefik.yml traefik` |

> O `traefik.yml` está junto do código desta aula. Com ele, tire o comentário da linha `certresolver` do `stack.yml`, e o cadeado sai sozinho.

**Nota para você:** o `traefik.yml` de `curso/arquivos/` foi conferido até onde dá sem um domínio público. A emissão do certificado precisa de um domínio de verdade: teste antes de gravar.

## Erro de propósito

**Tela:** rode o `docker stack deploy` num terminal sem os segredos.

> Ele não sobe pela metade. Diz qual variável falta.

## Tarefa

> Publique o seu. Pode ser num servidor barato, pode ser num computador velho em casa. Mande o endereço nos comentários.

## Fechamento

> Na última aula a gente olha para trás, e para o que vem depois.
