import smtplib


def subscribe(email):
    with smtplib.SMTP("localhost", 2525, timeout=1) as smtp:
        smtp.sendmail("news@shop.example", [email], "Subject: Welcome!\n\nThanks for subscribing.")
    
    return {"subscribed": email}
