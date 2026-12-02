from state.model import Particle


# @label update
def step(particle: Particle, dt: float) -> None:
    particle.position += particle.velocity * dt
