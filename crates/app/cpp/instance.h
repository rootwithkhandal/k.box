#pragma once
class QQmlApplicationEngine;
class QString;
void kbox_app_activate_window(const QString &token);
void kbox_app_watch_launcher(QQmlApplicationEngine &engine, int socket);
void kbox_app_launch(const QString &token, bool compose, const QString &mailto);
void kbox_app_notification_activated();
