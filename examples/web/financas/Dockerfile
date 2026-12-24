# A imagem de produção: só o executável, sem compilador nem shell, e sem ser
# root. Escrito por `titan gerar implantacao`: é do projeto, mude o que quiser.
#
#   titan construir
#   docker build -t financas:1 .
#
# A base precisa de uma glibc igual à da máquina do `titan construir`, ou mais
# nova.
FROM gcr.io/distroless/cc-debian12:nonroot
COPY financas /financas

# A pasta do volume, já com o dono certo.
WORKDIR /dados

ENV TITAN_ENDERECO=0.0.0.0:8000
EXPOSE 8000
HEALTHCHECK --interval=5s --timeout=4s --start-period=60s --start-interval=1s CMD ["/financas", "saude"]
ENTRYPOINT ["/financas"]
