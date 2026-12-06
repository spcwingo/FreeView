// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#ifndef LTI_IMAGESTAGEMANAGER_H
#define LTI_IMAGESTAGEMANAGER_H

// lt_lib_mrsid_core
#include "lti_imageStage.h"


LT_BEGIN_LIZARDTECH_NAMESPACE

/**
 * abstract class for managing a list of image stages
 *
 * The two most common uses of this class are passing a set of images to
 * the LTIMosaicFilter and a wrapper around image formats that support
 * multiple images in one file.
 *
 * LTIImageStageManager was first added to replace the static list of
 * LTIImageStage * passed to the LTIMosaicFilter to fix memory and
 * file handle resource limitations.
 */
class LTIImageStageManager : public LTIReferenceCountedObject
{
   LTI_REFERENCE_COUNTED_BOILERPLATE_BASE(LTIImageStageManager);
public:
   /**
    * create an image properties
    *
    * Note when done with the image stage call image->release().
    *
    * @param  imageNumber  number of the image (zero based)
    * @param  image        a pointer to the created image properties
    *
    */
   virtual LT_STATUS createImageProps(lt_uint32 imageNumber,
                                      LTIImage *&imageProps);
   
   /**
    * create an image stage
    *
    * Note when done with the image stage call imageStage->release().
    *
    * @param  imageNumber  number of the image (zero based)
    * @param  imageStage   a pointer to the created image stage
    *
    */
   virtual LT_STATUS createImageStage(lt_uint32 imageNumber,
                                      LTIImageStage *&imageStage) = 0;

   /**
    * get the number of images the object is managing
    */
   lt_uint32 getNumImages(void) const;

   /**
    * create an image stage that can be used as an overview of all
    * other images.  If an overview does not exsit this method returns
    * LT_STS_Success and sets imageStage to nullptr.
    *
    * @param  imageStage   a pointer to the created image stage
    */
   virtual LT_STATUS createOverviewImageStage(LTIImageStage *&imageStage);

protected:
   /**
    * The derived class needs to call this
    */
   virtual void setNumImages(lt_uint32 numImages) final;

private:
   lt_uint32 m_numImages;
};

#ifndef DOXYGEN_EXCLUDE

class LTIImageStageManager2 : public LTIImageStageManager
{
   LTI_REFERENCE_COUNTED_BOILERPLATE_BASE(LTIImageStageManager2);
public:
   /**
    * get the name of a given image/tile
    *
    * @param  imageNumber  id/number of the image
    * @param  imageName    a fileSpec to store the name into
    */
   virtual LT_STATUS getImageName(lt_uint32 imageNumber,
                                  LTFileSpec &imageName) = 0;

   /**
    * get the name of a given image/tile
    *
    * @param  imageNumber  id/number of the image
    * @param  baseName    a fileSpec to store the name into
    */
   virtual LT_STATUS getSupportFileBaseName(lt_uint32 imageNumber,
                                            LTFileSpec &baseName) = 0;
};

#endif

LT_END_LIZARDTECH_NAMESPACE

#endif // LTI_IMAGESTAGEMANAGER_H
