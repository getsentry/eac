PRICES = {"MUG": 12.00, "TEE": 24.00, "CAP": 18.00}
COUPONS = {"WELCOME10": 0.10, "SPRING25": 0.25}
SHIPPING = {"US": 5.00, "CA": 8.50}


def place_order(cart, country, coupon=None):
    items = [parse_line(line) for line in cart]
    subtotal = sum(item["price"] * item["quantity"] for item in items)
    if coupon:
        subtotal = apply_coupon(subtotal, coupon)

    return {
        "total": round(subtotal + shipping_cost(country), 2),
        "average_item_price": average_price(items),
    }


def parse_line(line):
    sku, _, quantity = line.partition(":")
    return {"sku": sku, "price": PRICES[sku], "quantity": quantity or 1}


def apply_coupon(subtotal, code):
    return subtotal * (1 - COUPONS[code.upper()])


def shipping_cost(country):
    return SHIPPING.get(country, 15.00)


def average_price(items):
    return round(sum(item["price"] for item in items) / len(items), 2)
