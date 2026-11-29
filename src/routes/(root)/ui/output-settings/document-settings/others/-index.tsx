import Metadata from './Metadata'
import StripExtras from './StripExtras'

type OthersProps = {
  mediaIndex: number
}

function Others({ mediaIndex }: OthersProps) {
  return (
    <div className="space-y-3">
      <StripExtras mediaIndex={mediaIndex} />
      <Metadata mediaIndex={mediaIndex} />
    </div>
  )
}

export default Others
