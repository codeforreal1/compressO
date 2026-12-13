/** Precise seconds per pixel for the first, small part of a scrub drag */
const SECONDS_PER_PIXEL = 0.02
/** Added speed per pixel as the drag gets farther, so long videos scrub faster */
const ACCELERATION_PER_PIXEL = 0.002

/**
 * Turns a horizontal drag into seconds: small moves are precise, while dragging farther speeds up
 * so a long video can be scrubbed without dragging across the whole screen. Dragging left gives a
 * negative time.
 */
export function getScrubbedSeconds(deltaX: number) {
  const direction = Math.sign(deltaX)
  const distance = Math.abs(deltaX)
  return (
    direction *
    (distance * SECONDS_PER_PIXEL + distance ** 2 * ACCELERATION_PER_PIXEL)
  )
}
