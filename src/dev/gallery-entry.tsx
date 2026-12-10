import ReactDOM from 'react-dom/client'
import '../global.css'

import ComponentGallery from './ComponentGallery'

const rootElement = document.getElementById('app')!
ReactDOM.createRoot(rootElement).render(<ComponentGallery />)
