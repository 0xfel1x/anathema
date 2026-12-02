import { LazyMotion, domAnimation } from "motion/react";
import Nav from "./components/Nav.jsx";
import Story from "./components/Story.jsx";
import Status from "./components/Status.jsx";
import Notes from "./components/Notes.jsx";
import Help from "./components/Help.jsx";
import Footer from "./components/Footer.jsx";

export default function App() {
  // motion drives the scroll story; everything else is css
  return (
    <LazyMotion features={domAnimation} strict>
      <div className="sky" aria-hidden="true" />
      <a className="skip" href="#main">
        Skip to content
      </a>
      <Nav />
      <main id="main">
        <Story />
        <Status />
        <Notes />
        <Help />
      </main>
      <Footer />
    </LazyMotion>
  );
}
