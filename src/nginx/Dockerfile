# Pinned to the stable line (patch updates only) so a rebuild never jumps to
# a new nginx with changed defaults; bump deliberately.
FROM nginx:1.30
RUN rm /etc/nginx/conf.d/default.conf
COPY nginx.conf /etc/nginx/conf.d