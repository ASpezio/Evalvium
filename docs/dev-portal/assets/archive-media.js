/* Archived recordings are not current photos. Closing an opt-in player
   pauses it, and no archived video can play while its disclosure is closed. */
(() => {
  'use strict';
  for(const d of document.querySelectorAll('details.archive-video')){
    const videos=[...d.querySelectorAll('video')];
    const pause=()=>{if(!d.open)videos.forEach(v=>v.pause())};
    d.addEventListener('toggle',pause);
    videos.forEach(v=>v.addEventListener('play',pause));
    pause();
  }
})();
