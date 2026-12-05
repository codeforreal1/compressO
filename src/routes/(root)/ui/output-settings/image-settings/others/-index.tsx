import Divider from '@/components/Divider'
import Metadata from './Metadata'
import WatermarkImage from './WatermarkImage'

type OthersProps = {
  mediaIndex: number
  /** Single-image preview only, and not when outputting SVG vectors */
  showWatermark?: boolean
}

function Others({ mediaIndex, showWatermark }: OthersProps) {
  return (
    <div>
      <Metadata mediaIndex={mediaIndex} />
      {showWatermark ? (
        <>
          <Divider className="my-3" />
          <WatermarkImage mediaIndex={mediaIndex} />
        </>
      ) : null}
    </div>
  )
}

export default Others
