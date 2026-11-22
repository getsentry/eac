"""The shop's request handlers. Errors are reported to Sentry and the customer gets a 500."""

import sentry_sdk

from app import checkout, newsletter

ROUTES = {
    "/checkout": checkout.place_order,
    "/newsletter": newsletter.subscribe,
}


def handle(path, body):
    try:
        return 200, ROUTES[path](**body)
    except Exception:
        sentry_sdk.capture_exception()
        return 500, {"error": "Something went wrong"}
