from layers.drift.step import step
from state.model import Particle


def test_step() -> None:
    particle = Particle(2, -3)
    step(particle, 0.5)
    assert particle.position == 0.5
    assert particle.velocity == -3
