"""The test Mosquitto broker of the E2E stack (`mosquitto` in tests/docker-compose.test.yml): the one
place the step files publish to it and read retained messages from it."""

import json
import threading

BROKER_HOST = "mosquitto"
BROKER_PORT = 1883


def publish(topic: str, payload, retain: bool = True) -> None:
    """Publish one message, QoS 1. A dict is sent as JSON, bytes or str as they are; an empty payload with
    `retain=True` deletes the retained message on `topic`."""
    import paho.mqtt.publish as paho_publish

    body = json.dumps(payload) if isinstance(payload, dict) else payload
    paho_publish.single(
        topic,
        payload=body,
        hostname=BROKER_HOST,
        port=BROKER_PORT,
        qos=1,
        retain=retain,
    )


def retained(topic: str, wait_s: float = 4.0):
    """The retained message on `topic` as a dict, or None when the broker holds none. A fresh
    subscription is what a late reader does, so this is also the late-subscriber check."""
    import paho.mqtt.client as mqtt

    got = {}
    arrived = threading.Event()
    client = mqtt.Client()

    def on_connect(c, _userdata, _flags, _rc):
        c.subscribe(topic, qos=1)

    def on_message(_c, _userdata, msg):
        if msg.retain and msg.payload:
            got["body"] = json.loads(msg.payload)
            arrived.set()

    client.on_connect = on_connect
    client.on_message = on_message
    client.connect(BROKER_HOST, BROKER_PORT, keepalive=10)
    client.loop_start()
    try:
        arrived.wait(wait_s)
    finally:
        client.loop_stop()
        client.disconnect()
    return got.get("body")
