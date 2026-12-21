ARG VERSION=1.24.1
FROM ghcr.io/abrechen2/sublarr:${VERSION}@sha256:cf3fcd81096d56d4c883bf7c55906a0597c050699c28523aaffa5d38007ea59c
COPY patch.py /tmp/lemonfiber-patch.py
RUN python3 -I /tmp/lemonfiber-patch.py \
 && rm /tmp/lemonfiber-patch.py
COPY NOTICE.md LICENSE /usr/share/doc/lemonfiber-sublarr/
USER 1000:1000
ENTRYPOINT []
CMD ["gunicorn", "--bind", "0.0.0.0:5765", "--worker-class", "gthread", "--workers", "1", "--threads", "100", "--timeout", "7200", "--graceful-timeout", "15", "--access-logfile", "-", "--access-logformat", "%(h)s %(t)s \"%(m)s %(U)s\" %(s)s %(b)s %(D)sus", "app:create_app()"]
