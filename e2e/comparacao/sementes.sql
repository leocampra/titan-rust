-- 2.000 produtos em 10 categorias, na tabela que a migração do Titan criou.
INSERT INTO produto (nome, categoria, preco, estoque)
SELECT 'Produto <' || i || '> & cia',
       (ARRAY['casa','papelaria','jardim','cozinha','livros','jogos','roupas','calçados','esporte','música'])[1 + i % 10],
       (i % 9973) / 100.0 + 1, i % 7
FROM generate_series(1, 2000) AS i;
ANALYZE produto;
