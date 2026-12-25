set sep to ASCII character 31
set vol to get sound volume
set playbackState to get player state
if playbackState is stopped then return vol as text
set t to get current track
if t is missing value then return vol as text
set elapsed to 0
set trackLength to 0
set art to ""
set performer to ""
set albumTitle to ""
set trackTitle to ""
try
    set secondsPlayed to get player position
    if secondsPlayed is not missing value then set elapsed to secondsPlayed as integer
end try
try
    set trackLength to get duration of t
end try
try
    set art to get artwork url of t
end try
try
    set performer to get artist of t
end try
try
    set albumTitle to get album of t
end try
try
    set trackTitle to get name of t
end try
return (vol as text) & sep & ((playbackState is playing) as text) & sep & elapsed & sep & trackLength & sep & art & sep & performer & sep & albumTitle & sep & trackTitle
