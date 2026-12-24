FROM dunglas/frankenphp:1-php8.4
RUN install-php-extensions pdo_pgsql pcntl opcache zip bcmath \
    && cp "$PHP_INI_DIR/php.ini-production" "$PHP_INI_DIR/php.ini"
COPY --from=composer:2 /usr/bin/composer /usr/bin/composer
# A imagem já traz um /app/public, e o create-project quer a pasta vazia.
WORKDIR /srv/loja
ENV COMPOSER_ALLOW_SUPERUSER=1
RUN composer create-project --no-dev --no-interaction --no-progress laravel/laravel . "^13.0" \
    && composer require --update-no-dev --no-interaction --no-progress laravel/octane \
    && php artisan octane:install --server=frankenphp --no-interaction
COPY . .
RUN composer dump-autoload --optimize --no-dev
# `optimize` guarda a configuração, as rotas e as páginas compiladas: precisa
# das variáveis, e por isso roda ao subir.
ENV MODO=php-server
CMD ["sh", "-c", "php artisan optimize > /dev/null && if [ $MODO = octane ]; then exec php artisan octane:frankenphp --host=0.0.0.0 --port=8000 --workers=$((2 * NUCLEOS)) --max-requests=100000; else exec frankenphp php-server -r public/ --listen :8000; fi"]
