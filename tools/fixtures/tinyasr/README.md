Synthetic test speech only (not a recording of a person). English phrase: "Hello. This is a test of local speech recognition." 16,000 Hz, mono, signed little-endian 16-bit. Generated with FFmpeg's flite filter, SLT voice:

    ffmpeg -f lavfi -i "flite=text='Hello. This is a test of local speech recognition.':voice=slt" -ar 16000 -ac 1 -f s16le hello.pcm
    gzip -n -9 -c hello.pcm > hello.s16le.gz

This QA fixture is outside the UI and is not included in the installers. The model data are separate; never add them here.
