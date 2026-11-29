FROM arm32v7/python:3.12-slim-bookworm

WORKDIR /usr/src/app

ENV PYTHONDONTWRITEBYTECODE 1
ENV PYTHONUNBUFFERED 1

RUN apt-get update && apt-get install -y \
    build-essential \
    python3-dev \
    libpq-dev \
    libffi-dev \
    cron \
    ninja-build \
    cmake \
    postgresql \
    gcc \
    python3-dev \
    musl-dev \
    git \
    locales \
    zlib1g \
    zlib1g-dev \
    libjpeg-dev \
    libpng-dev \
    libfreetype6-dev

COPY . /usr/src/app/

RUN install -m 0644 /usr/src/app/cron.d/unlucky-strike /etc/cron.d/unlucky-strike

RUN pip install --upgrade pip
RUN pip install --upgrade pip setuptools wheel
RUN pip install -r requirements.txt