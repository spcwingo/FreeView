// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#ifndef MRSIDIMAGEREADER_H
#define MRSIDIMAGEREADER_H

// lt_lib_mrsid_mrsidReader
#include "MrSIDImageReaderBase.h"
#include "lti_imageFilter.h"


LT_BEGIN_LIZARDTECH_NAMESPACE

class MrSIDImageStageManager;
class LTIMosaicFilter;
class MG2ImageReader;
class MG3SingleImageReader;
class MG4SingleImageReader;

/**
 * reader for MrSID images (MG2, MG3 and MG4)
 *
 * This class supports reading MrSID/MG2, MrSID/MG3, and MrSID/MG4 raster
 * images, including MG3 and MG4 composites.
 */
class MrSIDImageReader : public LTIImageFilter,
                         public MrSIDImageReaderInterface
{
   LTI_REFERENCE_COUNTED_BOILERPLATE(MrSIDImageReader);
public:
   /**
    * initializer
    *
    * Construct a MrSID reader from the given file.
    *
    * @param  fileSpec      file containing MrSID image
    * @param  useWorldFile  incorporate world file data when reading image
    * @param  memoryUsage   control memory resource usage
    * @param  streamUsage   control stream resource usage
    */
   LT_STATUS initialize(const LTFileSpec& fileSpec,
                        bool useWorldFile = false,
                        MrSIDMemoryUsage memoryUsage = MRSID_MEMORY_USAGE_DEFAULT,
                        MrSIDStreamUsage streamUsage = MRSID_STREAM_USAGE_DEFAULT);

   /**
    * initializer
    *
    * Construct a MrSID reader from the given stream.
    *
    * @param  stream        stream containing MrSID image (may not be nullptr)
    * @param  worldFileStream  stream containing world file data (may be nullptr)
    * @param  memoryUsage   control memory resource usage
    * @param  streamUsage   control stream resource usage
    */
   LT_STATUS initialize(LTIOStreamInf* stream,
                        LTIOStreamInf* worldFileStream = nullptr,
                        MrSIDMemoryUsage memoryUsage = MRSID_MEMORY_USAGE_DEFAULT,
                        MrSIDStreamUsage streamUsage = MRSID_STREAM_USAGE_DEFAULT);

   // LTIImageStage
   virtual lt_int64 getEncodingCost(const LTIScene& scene) const;
   virtual lt_uint32 getModifications(const LTIScene &scene) const;

   // MrSIDImageReaderInterface overrides
   lt_uint8 getNumLevels(void) const;
   bool isLocked(void) const;
   void setMaxWorkerThreads(int numThreads);
   int getMaxWorkerThreads() const;

   // for LizardTech internal use only
   const MrSIDImageStageManager &getManager(void) const;
   // for LizardTech internal use only
   const LTIMosaicFilter *getMosaicFilter(void) const;
   // for LizardTech internal use only
   const MG2ImageReader *getMG2ImageReader(void) const;
   // for LizardTech internal use only
   const MG3SingleImageReader *getMG3ImageReader(void) const;
   // for LizardTech internal use only
   const MG4SingleImageReader *getMG4ImageReader(void) const;

protected:
   LT_STATUS protectedInit(LTIOStreamInf *worldfile,
                           bool deleteImages);

   MrSIDImageStageManager *m_manager;
   LTIMosaicFilter *m_mosaicFilter;
   MrSIDSingleImageReaderBase *m_mrsidReader;
   lt_uint8 m_numLevels;
   bool m_isLocked;
};


LT_END_LIZARDTECH_NAMESPACE

#endif // MRSIDIMAGEREADER_H
