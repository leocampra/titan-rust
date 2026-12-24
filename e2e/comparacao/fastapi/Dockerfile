FROM python:3.14-slim
WORKDIR /app
COPY requirements.txt .
RUN pip install --no-cache-dir -r requirements.txt
COPY . .
# Um processo por núcleo, como a documentação sugere para um servidor só.
CMD ["sh", "-c", "exec fastapi run main.py --port 8000 --workers $NUCLEOS"]
