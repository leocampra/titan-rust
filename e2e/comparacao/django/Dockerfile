FROM python:3.14-slim
WORKDIR /app
COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt
COPY . .
ENV DJANGO_SETTINGS_MODULE=comparacao.settings PYTHONUNBUFFERED=1
# (2 x núcleos) + 1, a conta da documentação do gunicorn.
CMD ["sh", "-c", "exec gunicorn comparacao.wsgi --bind 0.0.0.0:8000 --workers $((2 * NUCLEOS + 1))"]
