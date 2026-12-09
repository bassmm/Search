(function () {
  'use strict';
  if (__HOSTS_JSON__.indexOf(location.hostname) < 0) return;
  var held = new WeakMap();
  function look(event) {
    var video = event.target;
    if (!(video instanceof HTMLVideoElement)) return;
    var player = video.closest('.html5-video-player');
    var ad = !!player && player.classList.contains('ad-showing');
    var was = held.get(video);
    try {
      if (ad) {
        if (!was) {
          held.set(video, { muted: video.muted });
          video.muted = true;
        }
      } else if (was) {
        held.delete(video);
        video.muted = was.muted;
      }
    } catch (e) {}
  }
  ['playing', 'timeupdate', 'durationchange', 'emptied'].forEach(function (type) {
    document.addEventListener(type, look, true);
  });
})();
